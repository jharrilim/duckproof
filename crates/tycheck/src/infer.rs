//! Type inference. Like duckstruct's, it doubles as a partial evaluator: literals keep their
//! values, operators fold, a condition with a known value selects its branch, and a call
//! re-evaluates the callee's body with the argument types so the result is as precise as the
//! inputs.

mod annotations;
mod call;
mod class_attrs;
mod class_def;
mod class_needed;
mod collections;
mod decorators;
mod definitions;
mod displays;
mod expressions;
mod flow;
mod imports;
mod library;
mod load_order;
mod matching;
mod lookup;
mod membership;
mod metaclass;
mod missing;
mod names;
mod namespace;
mod operators;
mod ops;
mod reads;
mod remember;
mod state;
mod sets;
mod statements;
pub(crate) mod strings;
mod summary;
mod unittest;
mod unseen;
mod uses;
mod why;
mod writes;

use crate::hash::{HashMap, HashSet, IndexMap};

use diagnostics::{Diagnostic, DiagnosticBundle, Rule, TextRange, TextSize};
use hir::{
  Annotation, AssignTarget, BinaryOp, BoolOp, CompareOp, DeleteTarget, Expr, ExprId, FunctionDef,
  LiteralValue, Module, ParamKind, Stmt, UnaryOp,
};

use crate::heap::Mark;
use crate::project::ProjectIndex;
use crate::scope::{Cause, Declared, Frame, FrameKind, MadeClosures, ModuleSnapshot, Scope, TestedClass};
use crate::signature::{Signature, SignatureParam};
use crate::ty::{self, Accessor, DescriptorKind, ObjectKind, ObjectRef, Ty};

/// A function definition as inferred during one run of the body it is in.
pub(crate) struct FuncInfo<'m> {
  pub def: &'m FunctionDef,
  /// The module it is defined in.
  pub module: usize,
  /// Defined at module level rather than inside a function.
  pub home_is_module: bool,
  /// Activation of the function (or module) body that was running when it was defined.
  pub home: u32,
  /// Variables outside the function that inferring its body changed: rebound, or holding an
  /// object the body changes.
  pub effects: Vec<String>,
  /// Code we do not evaluate holds it and may call it at any time.
  pub released: bool,
  /// For each parameter, whether the body may set attributes on the argument: a caller cannot
  /// assume an attribute it reads afterwards was there before.
  pub mutates: Vec<bool>,
  /// How many calls of it are being evaluated right now.
  pub active: u32,
  /// The class it is a method of, if it is defined directly in a class body.
  pub class: Option<usize>,
  /// The classes whose attributes were looked at while its definition was inferred, each with
  /// how many times it had been changed by then. What the definition requires of its
  /// arguments holds only while those classes are as they were.
  pub relied_on: Vec<(usize, u32)>,
  /// `__defaults__`, `__kwdefaults__` or `__code__` has been assigned on it: what it takes
  /// and does is no longer what its definition says.
  pub altered: bool,
  /// `functools.wraps` gave it another function's name (and docstring and the like): its
  /// `__name__` is not the one its definition has.
  pub renamed: bool,
  /// Made by a `def` run once: at a module's top level, outside any loop (see
  /// [`ClassInfo::made_once`]).
  pub made_once: bool,
  /// What each parameter's default value was when the `def` ran (language reference 8.7), by
  /// position in the definition's parameters, joined over the runs of the `def` seen; where it
  /// holds no object in the store (a module, a class, a function, a literal, a tuple of them).
  /// `None` for one with no default, or one whose default is not kept.
  pub defaults: Vec<Option<Ty>>,
  /// Something was set on it where which run of its `def` made it was not known (see
  /// `Ty::Function`): what it has is not known.
  pub attrs_lost: bool,
  /// Wrapped by `functools.lru_cache` or `functools.cache`: a call through the name may be
  /// answered from the cache without the body running, and gives what an earlier call gave
  /// (`cached_results`) or what the body gives now.
  pub cached: bool,
  /// What calls of it through the cache have given so far, each with the arguments it was
  /// called with (the object first, for a method), detached; `None` for arguments not told
  /// apart (see `cached`, and `TyCheck::call_cached`).
  pub cached_results: Vec<(Option<Vec<Ty>>, Ty)>,
  /// For a coroutine function (`async def`), what awaiting what calling it gives gives: what
  /// its body returns, where that is known.
  pub awaited_ret: Option<Ty>,
  /// The functions whose definitions what this one requires of its arguments was worked out
  /// from, through the calls its body makes.
  pub relied_on_functions: Vec<usize>,
  /// The name its module had it under was given something else from outside the module
  /// (`module.load = fake`, `mock.patch("module.load")`): calls through the name may no
  /// longer reach it.
  pub replaced: bool,
  /// Parameters whose requirements come, at least in part, from a standard library stub:
  /// not proven, so an argument that breaks one is a warning.
  pub stub_constrained: HashSet<String>,
  /// Where its body, gone through on its own, uses its parameters.
  pub uses: Vec<uses::Use>,
  /// Parameters the body goes through to the end on some path (see `Frame::gone_through`).
  pub gone_through: HashSet<String>,
  /// Parameters the body goes through again on some path, after going through them to the
  /// end: an iterator given for one gives nothing the second time.
  pub gone_again: HashSet<String>,
  /// Attributes its body reads from its first parameter through `getattr` with no default, under
  /// names worked out (`getattr(self, f"visit_{kind}")`), with where: as `FirstParamUse::reads`
  /// has those written out. Not those read inside a `try` that catches `AttributeError`, nor
  /// `__dunder__` ones.
  pub read_by_name: Vec<(String, TextRange)>,
  /// The attributes of classes of the project its body, or a body defined in it, assigns, by
  /// class and name: what they hold is not known once it may have run unseen.
  pub class_writes: Vec<(usize, String)>,
  /// The attributes its body, or a body defined in it, assigns through names it does not bind,
  /// by name and attribute (`Counted.calls += 1` in a method of `Counted`): what the name holds
  /// is looked up when it runs (4.2.2), and may not be bound yet where it is defined.
  pub name_writes: Vec<(String, String)>,
}

/// Whether `value` is plain: a number, string, `bool`, `None`, or a tuple of those, which no
/// class can have made a data descriptor of.
fn plain_value(value: &Ty) -> bool {
  match value {
    Ty::Int(_) | Ty::Float(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::Bool(_) | Ty::None | Ty::Never => true,
    Ty::Tuple(items) => items.iter().all(plain_value),
    Ty::TupleOf(item) => plain_value(item),
    Ty::Union(members) => members.iter().all(plain_value),
    _ => false,
  }
}

pub(crate) struct ClassInfo {
  /// What Python gave it as `__module__` when it made it: the `__name__` of the module whose
  /// code made it, as that was then (3.3.3.6).
  pub dunder_module: Ty,
  /// The name it was defined under.
  /// The module whose code made it.
  /// Outside the project only through `unittest.TestCase`, which does nothing to how its
  /// subclasses' attributes are read: what the project's classes give it is what it has.
  pub plainly_outside: bool,
  pub module: usize,
  pub name: String,
  /// Class-level attributes and methods.
  pub attrs: class_attrs::Attrs,
  pub mro: Vec<usize>,
  /// The bases its class statement, or the call that made it, listed, where each is a class
  /// of the project (none listed, or only `object`: empty), and the order they give is the
  /// one `mro` holds. `None` where one is not, or that order is not known.
  pub bases: Option<Vec<usize>>,
  /// Inherits from something that is not a class of the project (a framework class, say), so
  /// it may have attributes we cannot see.
  pub opaque: bool,
  /// Defines or inherits `__getattribute__`: reading any attribute may give anything.
  pub reads_hooked: bool,
  /// Inherits from the builtin `dict` (`class attrdict(dict)`), and from nothing else outside the
  /// project: its objects each hold a dict, under [`HELD_DICT`], that what `dict` answers for
  /// (subscripting, `len`, `in`, going through it, its methods) goes to, unless the project's
  /// classes answer for it themselves. It is still opaque: a name it does not define may be one
  /// `dict` has.
  pub holds_dict: bool,
  /// Inherits from the builtin `classmethod` or `staticmethod`, and from nothing else outside
  /// the project: its objects are such methods, each holding, under [`HELD_FUNCTION`], the
  /// function it was made with, which reading one through a class or an object binds as the
  /// builtin's `__get__` does, unless a class of the project defines `__get__`. It is still
  /// opaque: a name it does not define may be one the builtin has.
  pub wraps_function: Option<DescriptorKind>,
  /// The standard library's classes among the bases the class statement lists (8.8), by the
  /// number of each one's stub. `None` where a base is not known, so that there may be others.
  pub library_bases: Option<Vec<u32>>,
  /// Why it, as a whole, was first taken to be changed in a way not followed (replaced, handed
  /// to code not followed, given attributes under names not known), when the run explains that
  /// (`--why`).
  pub why: Option<std::rc::Rc<crate::heap::GivenUp>>,
  /// Why each attribute was first given up on, when the run explains that.
  pub attr_why: HashMap<String, std::rc::Rc<crate::heap::GivenUp>>,
  /// Defines `__getattr__`: reading an attribute it does not have may give anything, so it is
  /// as opaque as one with bases not seen ([`TyCheck::is_opaque`]). What it inherits from is
  /// still known: Python finds `__class__` without asking `__getattr__`.
  pub getattr_hooked: bool,
  /// Defines or inherits `__setattr__` or `__delattr__`: assigning an attribute may do anything.
  pub writes_hooked: bool,
  /// Calling the class may not give an instance set up by `__init__`: it has `__new__`, or a
  /// metaclass.
  pub construction_unknown: bool,
  /// Construction is unknown only because a metaclass makes the class, its own or one it
  /// inherits: what it inherits is listed, and it has no `__new__`. The metaclass may still
  /// replace what the class body defines.
  pub made_by_metaclass: bool,
  /// The metaclass that makes it, its own or one it inherits, when that is a class of the
  /// project.
  pub metaclass: Option<usize>,
  /// Its metaclass as Python picks it where the class is made (3.3.3.3), what `type(C)` gives:
  /// a class of the project (`Ty::Class`), or of the standard library (`Ty::Stub`), `type`
  /// included. `None` where that is not known.
  pub made_by: Option<Ty>,
  /// Every string literal its body writes; see [`hir::ClassDef::strings`].
  pub strings: Vec<String>,
  /// The attributes its body binds only to a plain value; see
  /// [`hir::ClassDef::plain_values`].
  pub plain_values: Vec<String>,
  /// Attributes a function held by code that is not followed assigns on the class: that code
  /// may run it at any time, so what the class holds under them is never known again.
  pub volatile: Vec<String>,
  /// Attributes a function body assigns on the class, as found where the body was checked on
  /// its own: the class holds them only once the function runs (8.7), so code followed reads
  /// what the class holds on its path, and a body checked on its own, which runs at a time not
  /// known, does not know what it finds under them.
  pub written_in_bodies: Vec<String>,
  /// A metaclass of the project: what it inherits from outside the project is only `type`,
  /// so making a class with it can be followed.
  pub metatype: bool,
  /// Given attributes under names that are not known (`setattr(cls, name, value)`), by its
  /// metaclass or anything else: a value its body wrote may have been replaced. What it
  /// defines is taken to be there still, and what is found through it is a warning.
  pub set_by_name: bool,
  /// Its metaclass, or a base from outside the project that is not a builtin class, may
  /// decide what counts as an instance (`__instancecheck__`, `ABC.register`): that an object
  /// does not inherit from it does not say `isinstance` is false.
  pub checks_instances: bool,
  /// How many times the class has been changed after it was created: an attribute assigned
  /// on it, or the class handed to code that is not followed.
  pub patches: u32,
  /// Has a base outside the project or a metaclass, on itself or a class it inherits from.
  /// Whatever made it may have turned the values written in its body into something else,
  /// as `enum.Enum` and `typing.NamedTuple` do.
  pub outside: bool,
  /// The classes whose attributes are certainly found before those of any class outside the
  /// project, in order: the class itself, and its first base while that is a project class.
  /// The whole resolution order when nothing outside is involved.
  pub trusted: Vec<usize>,
  /// Its `__bases__` or `__class__` was assigned, or something else changed it in a way that
  /// was not followed: any attribute may have been replaced, and what it inherits is not known.
  pub replaced: bool,
  /// Code that is not followed has had hold of the class (`register(Model)`): it may have
  /// replaced any attribute, as with `replaced`, though it rarely does.
  pub handed_on: bool,
  /// Made by a `class` statement run once: at a module's top level, outside any loop. The
  /// class is then one object, and `is` can say so (6.10.3); a statement run again makes
  /// another class, which the checker may hold under the same id.
  pub made_once: bool,
  /// What its instances are declared to have: `name: T` in the class body, and `self.name: T`
  /// in a method. Each with the module the annotation is to be read in.
  pub declared: IndexMap<String, (usize, Annotation)>,
  /// Those of `declared` that its body declares: what the class holds, whose `__get__`, if it has
  /// one, gives what reading the attribute of an instance does (3.3.2.2).
  pub declared_in_body: HashSet<String>,
  /// Its body defines `__get__` under `if TYPE_CHECKING:`: not there as the program runs, but said
  /// to type checkers to be how reading an attribute that holds one of its objects is answered.
  pub says_get: bool,
  /// The class statement has decorators, which may give it attributes (`dataclass`).
  pub decorated: bool,
  /// `dataclasses.dataclass` made it as the checker models it: its `__init__` is the one written
  /// out for it, or its own or an inherited one where it makes none. Only then does the
  /// decorator give the class back; otherwise what it gives is not known.
  pub dataclass: bool,
  /// Its body begins with a docstring, which Python puts in its namespace as `__doc__`.
  pub docstring: bool,
  /// It was changed in a way the checker does not follow by the project's own code: a
  /// descriptor's `__set_name__`, a dunder assigned, `locals()` in its body. Not by being
  /// handed to code outside the project, which `replaced` also covers.
  pub changed_in_project: bool,
  /// The names its `__slots__` lists, and whether it has one that is not written out.
  pub slots: Vec<String>,
  pub slots_unknown: bool,
  /// Built on `unittest.TestCase`, itself or through a class it inherits: unittest makes one
  /// for each of its test methods and runs it. The module that defines it and its name.
  pub test_case: Option<(usize, TextRange)>,
  /// Certainly skipped by a unittest decorator (`unittest.skipIf(True, ...)`): unittest does not
  /// run its tests.
  pub skipped: bool,
  /// A base its class statement lists is not a class known at all (`class OLMap(self.widget)`
  /// in a method checked on its own): it may be a subclass of any class of the project, and
  /// what it sets may be set on objects of that class.
  pub unknown_base: bool,
  /// The attributes written on the class, after its body, with a value that may not be plain
  /// (a number, string, `None`, or a tuple of those): one that may be a data descriptor,
  /// which would take a write on an object of the class. An attribute updated from itself
  /// with a number or string written out (`Field.creation_counter += 1`) stays plain.
  pub impure_writes: Vec<String>,
  /// How many times an attribute it holds was given up on for good (see
  /// [`TyCheck::class_attr_unknown`]).
  pub attrs_given_up: u32,
}

/// What an attribute holds when the class cannot be relied on to say.
static UNKNOWN: Unknown = Unknown(Ty::External);

/// A type to keep in a `static`: `Ty::External`, which shares nothing with anything.
struct Unknown(Ty);

// SAFETY: it only ever holds `Ty::External`, which has no part shared through an `Rc`.
unsafe impl Sync for Unknown {}

impl std::ops::Deref for Unknown {
  type Target = Ty;
  fn deref(&self) -> &Ty {
    &self.0
  }
}

/// Whether comparing a value of this type may run a comparison method nothing is known
/// of, which may give anything: the value itself is not known.
fn may_compare_as_it_likes(ty: &Ty) -> bool {
  match ty {
    // What a parameter must have says nothing of how it compares.
    Ty::External | Ty::Duck(_) | Ty::Callable { .. } | Ty::Iterable(_) => true,
    Ty::Union(members) => members.iter().any(may_compare_as_it_likes),
    _ => false,
  }
}

/// `__name__`-style attributes, many of which every object has (`__dict__`, `__class__`,
/// `__doc__`) without its class defining them.
/// Methods Python treats as class or static methods without their being decorated as such:
/// their first parameter is not an instance.
pub(crate) const IMPLICIT_CLASS_METHODS: &[&str] =
  &["__init_subclass__", "__class_getitem__", "__new__"];

/// The methods that answer when objects are compared, as sorting and searching do.
/// The data descriptors `type` has, which answer on a class before what its body gave it.
const TYPE_DESCRIPTORS: &[&str] = &[
  "__name__",
  "__qualname__",
  "__module__",
  "__doc__",
  "__dict__",
  "__bases__",
  "__mro__",
  "__abstractmethods__",
  "__annotations__",
  "__type_params__",
  "__text_signature__",
  "__weakrefoffset__",
  "__basicsize__",
  "__itemsize__",
  "__flags__",
  "__dictoffset__",
];

pub(super) const COMPARING: &[&str] = &["__eq__", "__ne__", "__lt__", "__le__", "__gt__", "__ge__"];

/// The method that answers when an object is looked for with `in`: compared for equality.
pub(super) const EQUALITY: &[&str] = &["__eq__"];

/// The methods that answer when an object is formatted into a string with `%`.
pub(super) const FORMATTING: &[&str] = &[
  "__str__",
  "__repr__",
  "__unicode__",
  "__int__",
  "__index__",
  "__float__",
];

/// The methods that answer when an object is put in a set or used as a key.
pub(super) const HASHING: &[&str] = &["__hash__", "__eq__"];

/// The methods that answer when an object is shown, added up or tested.
pub(super) const SHOWING: &[&str] = &[
  "__repr__",
  "__str__",
  "__format__",
  "__add__",
  "__radd__",
  "__bool__",
  "__len__",
  "__hash__",
];

/// Whether a value of this type, as one operand of an operator, only answers for operands of
/// its own kind: a number, string, `None` or builtin collection. If the other operand is not
/// one of those, it is the other operand that has to define the operator. (An object of a
/// class that defines the reflected method, by contrast, can answer for anything.)
fn answers_for_its_own_kind(ty: &Ty) -> bool {
  matches!(
    ty,
    Ty::Int(_) | Ty::Float(_) | Ty::Bool(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::None | Ty::Tuple(_) | Ty::TupleOf(_)
  ) || ty.is_collection()
}

// The operator methods a builtin collection's class does not define, on Python 2 and 3 alike:
// syntax that needs one of them raises `TypeError`. A collection answers ordering on its own
// terms (a dict orders on Python 2, not 3), so ordering is never listed. Only the methods
// `TyCheck::defines_operator` is asked about need be.

/// What a `list` lacks.
const LIST_LACKS: &[&str] = &[
  "__radd__",
  "__sub__",
  "__rsub__",
  "__truediv__",
  "__rtruediv__",
  "__neg__",
];

/// What a `tuple` or `str` lacks: a list's lacks, and changing or deleting an item.
const SEQUENCE_LACKS: &[&str] = &[
  "__setitem__",
  "__delitem__",
  "__radd__",
  "__sub__",
  "__rsub__",
  "__truediv__",
  "__rtruediv__",
  "__neg__",
];

/// What a `set` or `frozenset` lacks: it has no items to look up, and of arithmetic only
/// difference.
const SET_LACKS: &[&str] = &[
  "__getitem__",
  "__setitem__",
  "__delitem__",
  "__add__",
  "__radd__",
  "__mul__",
  "__rmul__",
  "__truediv__",
  "__rtruediv__",
  "__neg__",
];

/// What a `dict` lacks: arithmetic of any kind.
const DICT_LACKS: &[&str] = &[
  "__add__",
  "__radd__",
  "__sub__",
  "__rsub__",
  "__mul__",
  "__rmul__",
  "__truediv__",
  "__rtruediv__",
  "__neg__",
];

/// A read of an attribute: the module it is in, the name read and where.
type AttributeRead = (usize, String, TextRange);

fn is_dunder(attr: &str) -> bool {
  attr.len() > 4 && attr.starts_with("__") && attr.ends_with("__")
}

/// Whether assigning `attr` on a class changes what the class is, or how its attributes and
/// objects are found and made, beyond what it then holds under the name: what was found of
/// its hooks when it was made would no longer hold.
fn changes_class(attr: &str) -> bool {
  matches!(
    attr,
    "__bases__"
      | "__class__"
      | "__dict__"
      | "__mro__"
      | "__slots__"
      | "__getattr__"
      | "__getattribute__"
      | "__setattr__"
      | "__delattr__"
      | "__new__"
      | "__call__"
      | "__init_subclass__"
      | "__set_name__"
      | "__get__"
      | "__set__"
      | "__delete__"
      | "__instancecheck__"
      | "__subclasscheck__"
      | "__class_getitem__"
  )
}

/// Python's C3 linearization: the order in which class `id` and its ancestors are searched for
/// an attribute. `None` if the bases cannot be ordered consistently.
pub(super) fn linearize(id: usize, bases: &[usize], classes: &[ClassInfo]) -> Option<Vec<usize>> {
  let mut sequences: Vec<Vec<usize>> = bases
    .iter()
    .map(|base| classes[*base].mro.clone())
    .collect();
  sequences.push(bases.to_vec());
  let mut order = vec![id];
  loop {
    sequences.retain(|sequence| !sequence.is_empty());
    if sequences.is_empty() {
      return Some(order);
    }
    // The next class is the head of some sequence that no other sequence has further down.
    let next = sequences
      .iter()
      .map(|sequence| sequence[0])
      .find(|candidate| {
        sequences
          .iter()
          .all(|sequence| !sequence[1..].contains(candidate))
      })?;
    order.push(next);
    for sequence in &mut sequences {
      sequence.retain(|class| *class != next);
    }
  }
}

/// Beyond this many states recorded for a `try` body, a handler starts from what is known of
/// the body as a whole: whatever it changed is not known.
const MAX_TRY_STATES: usize = 64;

/// The states a `try`'s handler may start from (see [`TyCheck::record_try_state`]): `None` once
/// there are too many to keep.
struct TryStates {
  /// Where the `try` is: how many functions deep, calls deep, and frames deep.
  at: (usize, u32, usize),
  states: Option<Vec<Scope>>,
  /// Its handlers catch only `ImportError`: one starts only from a statement that may raise
  /// it (see [`Raises`]), not from every statement.
  import_only: bool,
}

/// What the statements evaluated so far may have raised, counted while a `try` whose handlers
/// catch only `ImportError` is being gone through (8.4): a statement that adds to neither
/// count raised nothing such a handler catches. Anything, where code not followed ran (a call
/// to the standard library or to something not known, a function of the project run without
/// being followed) or a value not known was had, whose methods may run any code when used;
/// `ImportError`, where a module may not be found or may not bind a name imported from it.
/// What a `raise` raises is handed to the handlers as it is (see [`TyCheck::abandon`]).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Raises {
  anything: u64,
  import: u64,
}

/// Something that runs when a body is left, however it is left.
#[derive(Clone)]
enum Pending<'m> {
  /// The body of a `finally`.
  Finally(&'m [Stmt]),
  /// `__exit__` of this context manager, or for `async with` (`true`) `__aexit__`, awaited.
  Exit(Ty, bool),
}

/// Where, among what is written on a class on a path (`Scope::class_attrs`), the values
/// `setattr(cls, name, value)` put on it are kept when the name is not known but is known not to
/// have been an attribute of the class then (`hasattr(cls, name)` was false): values that add
/// attributes and replace none. Joined, with [`Ty::Absent`]: an attribute the class does not
/// otherwise have may be one of them, or not there (see `TyCheck::class_attribute_through`). No
/// attribute can have this name.
pub(crate) const GIVEN_BY_NAME: &str = "\0given by name";

/// Beside [`GIVEN_BY_NAME`], the classes of the standard library whose own names those values
/// were given under, as [`Ty::Stub`]s (each name taken from iterating that class's `__dict__`),
/// or `Unknown` among them where one was not: names outside them hold none of the values.
pub(crate) const GIVEN_FROM: &str = "\0given from";

/// The attributes every function has, which are not kept in its `__dict__` (data model 3.2),
/// with their names on Python 2.
const FUNCTION_SLOTS: &[&str] = &[
  "__doc__",
  "__name__",
  "__qualname__",
  "__module__",
  "__defaults__",
  "__code__",
  "__globals__",
  "__dict__",
  "__closure__",
  "__annotations__",
  "__kwdefaults__",
  "__type_params__",
  "__builtins__",
  "__class__",
  "__func__",
  "__self__",
  "func_doc",
  "func_name",
  "func_defaults",
  "func_code",
  "func_globals",
  "func_dict",
  "func_closure",
];

/// A `try` (or `with`) whose handlers are waiting for what its body raises.
#[derive(Debug, Clone)]
struct CatchFrame {
  catches: Catches,
  /// The builtin exception classes its handlers name, by their stubs' ids: what else they catch
  /// is what inherits from these. `None` where one of them may catch anything a body raises
  /// (`except:`, or a class that is not a builtin one named as such).
  classes: Option<Vec<u32>>,
  /// The count of tests of unknown outcome passed when the body started.
  conditional: u32,
  /// How many function bodies and calls deep the body started.
  fn_depth: usize,
  call_depth: u32,
}

/// A dict, set or list a `for` loop is going through (built-in types, "Iterator Types"): a dict or
/// set whose size changes before the loop's next step makes that step raise `RuntimeError`; a
/// list does not, but the loop skips the item after each one taken out.
#[derive(Debug, Clone)]
struct Iterated {
  object: crate::ty::ObjId,
  kind: IteratedKind,
  /// The loop variable holding the key the step is at, for a dict or set (or its keys or
  /// items): putting under it, or adding it, changes nothing.
  key: Option<String>,
  /// The tests of unknown outcome passed when the step began.
  conditional: u32,
  /// How many loops' exits were being collected when the loop began: its own are the next.
  depth: usize,
  /// How many function bodies deep the loop is: its key variable is a name only there.
  fn_depth: usize,
  /// Whether the object stands for several, and the place the loop goes through it by: a
  /// variable, or attributes of one (`self.items`).
  summary: bool,
  name: Option<String>,
  /// Where the loop says what it goes through.
  iter: TextRange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IteratedKind {
  Dict,
  Set,
  List,
}

/// Which of the failures the checker reports a handler catches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Catches {
  attribute: bool,
  type_error: bool,
  index: bool,
  /// A key a dict certainly does not hold, looked up.
  key: bool,
  zero_division: bool,
  /// A value of the right type that will not do (`ValueError`).
  value: bool,
  /// A name read before it is assigned.
  name: bool,
  /// A failed import. Not something the checker reports, but an import of a module outside
  /// the project may fail into a handler for it.
  import: bool,
  /// A dict or set that changed size while a loop went through it (`RuntimeError`).
  runtime: bool,
  /// It is ready for a value of the wrong type in particular (`except TypeError`,
  /// `pytest.raises(...)`), rather than for anything: one is passed on purpose.
  wrong_type: bool,
}

impl Catches {
  const ALL: Catches = Catches {
    attribute: true,
    type_error: true,
    index: true,
    key: true,
    zero_division: true,
    value: true,
    name: true,
    import: true,
    runtime: true,
    wrong_type: false,
  };

  /// What a `with` that says it catches what its body raises does.
  const EXPECTED: Catches = Catches {
    wrong_type: true,
    ..Catches::ALL
  };

  fn union(self, other: Catches) -> Catches {
    Catches {
      attribute: self.attribute || other.attribute,
      type_error: self.type_error || other.type_error,
      index: self.index || other.index,
      key: self.key || other.key,
      zero_division: self.zero_division || other.zero_division,
      value: self.value || other.value,
      name: self.name || other.name,
      import: self.import || other.import,
      runtime: self.runtime || other.runtime,
      wrong_type: self.wrong_type || other.wrong_type,
    }
  }

  /// What `except name:` catches, for a builtin exception. `None` for a name that is not one
  /// known here.
  fn of_builtin(name: &str) -> Option<Catches> {
    let none = Catches::default();
    Some(match name {
      "BaseException" | "Exception" => Catches::ALL,
      "AttributeError" => Catches {
        attribute: true,
        ..none
      },
      "TypeError" => Catches {
        type_error: true,
        wrong_type: true,
        ..none
      },
      "IndexError" => Catches {
        index: true,
        ..none
      },
      "KeyError" => Catches { key: true, ..none },
      "RuntimeError" => Catches { runtime: true, ..none },
      "LookupError" => Catches {
        index: true,
        key: true,
        ..none
      },
      "ZeroDivisionError" | "ArithmeticError" => Catches {
        zero_division: true,
        ..none
      },
      "ValueError" => Catches { value: true, ..none },
      "ImportError" | "ModuleNotFoundError" => Catches {
        import: true,
        ..none
      },
      "NameError" | "UnboundLocalError" => Catches { name: true, ..none },
      "AssertionError"
      | "BufferError"
      | "EOFError"
      | "FloatingPointError"
      | "GeneratorExit"
      | "KeyboardInterrupt"
      | "MemoryError"
      | "NotImplementedError"
      | "OSError"
      | "IOError"
      | "EnvironmentError"
      | "OverflowError"
      | "RecursionError"
      | "ReferenceError"
      | "StopIteration"
      | "StopAsyncIteration"
      | "SyntaxError"
      | "IndentationError"
      | "SystemError"
      | "SystemExit"
      | "UnicodeError"
      | "UnicodeDecodeError"
      | "UnicodeEncodeError"
      | "UnicodeTranslateError"
      | "FileNotFoundError"
      | "FileExistsError"
      | "PermissionError"
      | "TimeoutError"
      | "ConnectionError"
      | "BrokenPipeError"
      | "IsADirectoryError"
      | "NotADirectoryError"
      | "InterruptedError"
      | "ProcessLookupError"
      | "ChildProcessError"
      | "BlockingIOError" => none,
      _ => return None,
    })
  }

  /// Whether a diagnostic by this rule is about something one of these would catch.
  fn catches(self, rule: Rule) -> bool {
    match rule.problem() {
      Rule::MissingAttribute => self.attribute,
      Rule::IndexOutOfRange => self.index,
      Rule::MissingKey => self.key,
      Rule::DivisionByZero => self.zero_division,
      Rule::BadValue => self.value,
      Rule::Unbound | Rule::MaybeUnbound => self.name,
      Rule::MissingName => self.import,
      Rule::ChangedDuringIteration => self.runtime,
      // Something missing an attribute, or of the wrong kind: either.
      Rule::DuckConstraint => self.attribute || self.type_error,
      Rule::Arity
      | Rule::MissingArgument
      | Rule::KeywordArgument
      | Rule::NotCallable
      | Rule::NotIterable
      | Rule::NotSized
      | Rule::NotAClass
      | Rule::NotAnException
      | Rule::NotSubscriptable
      | Rule::NotAwaitable
      | Rule::UnsupportedOperand
      | Rule::BadFormat => self.type_error,
      // Python raises nothing for it, but it is there on purpose.
      Rule::Annotation => self.wrong_type,
      // Nothing is raised there (a `reveal_type`); or what the function called raises, which was
      // asked about where it does (`type::failing-call`).
      _ => false,
    }
  }
}

/// See [`Usage::refusing_none`].
struct RefusingNone {
  function: String,
  arguments: Vec<ExprId>,
  /// One was `None`: the call raises.
  refused: bool,
}

/// Methods builtin types have on Python 2 and not on 3, by type: typeshed describes Python 3
/// alone, and code still run on Python 2 calls them.
const PY2_METHODS: &[(&str, &str)] = &[
  ("dict", "has_key"),
  ("dict", "iteritems"),
  ("dict", "iterkeys"),
  ("dict", "itervalues"),
  ("dict", "viewitems"),
  ("dict", "viewkeys"),
  ("dict", "viewvalues"),
];

/// Special names some builtin type or function has on Python 2, and not on 3: that typeshed's stubs
/// do not list one says nothing of code still run there.
const PY2_SPECIAL: &[&str] = &[
  "__cmp__",
  "__coerce__",
  "__delslice__",
  "__div__",
  "__getslice__",
  "__hex__",
  "__idiv__",
  "__long__",
  "__members__",
  "__methods__",
  "__nonzero__",
  "__oct__",
  "__rdiv__",
  "__setslice__",
  "__unicode__",
];

/// Special names that typeshed's stubs leave out where objects do have them: on every object, on
/// those of a class written in Python, on a `float` or a `tuple`.
const UNLISTED_SPECIAL: &[&str] = &[
  "__firstlineno__",
  "__ge__",
  "__getformat__",
  "__getnewargs__",
  "__gt__",
  "__le__",
  "__lt__",
  "__set_format__",
  "__setformat__",
  "__static_attributes__",
  "__weakref__",
];

/// Special methods of what can be gone through, measured, subscripted, entered or awaited, which a
/// function is not.
const ASKED_OF_TYPES: &[&str] = &[
  "__aenter__",
  "__aexit__",
  "__aiter__",
  "__anext__",
  "__await__",
  "__contains__",
  "__enter__",
  "__exit__",
  "__getitem__",
  "__iter__",
  "__len__",
  "__next__",
];

/// See [`state::Assigned::special_in_strings`].
fn special_in_strings(module: &Module) -> Vec<String> {
  let named = |callee: ExprId| matches!(&module.exprs[callee], Expr::Name(name) if name == "hasattr" || name == "getattr");
  let asked: HashSet<ExprId> = module
    .exprs
    .iter()
    .filter_map(|(_, expr)| match expr {
      Expr::Call { callee, args, .. } if named(*callee) => args.get(1).copied(),
      _ => None,
    })
    .collect();
  let strings = module.exprs.iter().filter_map(|(id, expr)| match expr {
    Expr::Str(text) if ASKED_OF_TYPES.contains(&&**text) && !asked.contains(&id) => Some(text.to_string()),
    _ => None,
  });
  strings.collect()
}

/// What a function has under a special name on every version of Python, and a method bound to an object
/// from it (data model 3.2, "User-defined functions").
const FUNCTION_ATTRIBUTES: &[&str] = &[
  "__call__",
  "__closure__",
  "__code__",
  "__defaults__",
  "__dict__",
  "__doc__",
  "__get__",
  "__globals__",
  "__module__",
  "__name__",
];

/// Where an object of a class that inherits from `dict` keeps the dict it is (see
/// [`ClassInfo::holds_dict`]): a name no attribute can have, so nothing that names attributes
/// reaches it.
pub(crate) const HELD_DICT: &str = "<dict>";

/// Where an object of a class built on `classmethod` or `staticmethod` keeps the function it was
/// made with (see [`ClassInfo::wraps_function`]): its `__func__`, which is not in its `__dict__`.
pub(crate) const HELD_FUNCTION: &str = "<func>";

/// `attr` as Python stores it when it is written in a method of class `class`: `__x` is `_Class__x`
/// (6.2.1).
pub(crate) fn mangled<'a>(class: &str, attr: &'a str) -> std::borrow::Cow<'a, str> {
  let class = class.trim_start_matches('_');
  match attr.starts_with("__") && !attr.ends_with("__") && !class.is_empty() {
    true => format!("_{class}{attr}").into(),
    false => attr.into(),
  }
}

/// `attr`, as Python stores it, as it is written in the class it is private to, if it is (see
/// [`mangled`]).
pub(crate) fn as_written(attr: &str) -> &str {
  match attr.starts_with('_').then(|| attr.find("__")).flatten() {
    Some(at) => &attr[at..],
    None => attr,
  }
}

/// Said of a finding that rests on an annotation.
const ANNOTATION_NOTE: &str = "this rests on a type annotation, which Python does not enforce";

/// Said instead where some attribute is taken to be what calling a class gives.
const GIVEN_NOTE: &str = "this rests on a type annotation, which Python does not enforce, or on an attribute holding \
  only what the methods of its class give it";

/// Said instead where some value came by way of what may have been replaced out of sight.
const UNSEEN_NOTE: &str = "this rests on a type annotation, which Python does not enforce, or on a method or class that \
  code not followed may have changed";

/// A function to go through as it is declared once every module has run, with the names of the
/// classes around it.
/// Where a type alias is: the module, and which of its aliases (see [`TyCheck::type_alias`]).
type AliasAt = (usize, usize);

/// What a function gone through as it is declared was told objects of each class it asked about
/// are declared to have (see [`AsDeclared::seen`]).
pub(super) type DeclaredSeen = Vec<(usize, DeclaredAttributes)>;

/// The attributes objects of a class are declared to have, and what each holds.
type DeclaredAttributes = std::rc::Rc<Vec<(String, Ty)>>;

/// Why an attribute a method sets on its object is not among what [`TyCheck::attributes_given`]
/// gives objects of the class: where, if at one place (the module and span), and what.
#[derive(Clone, Debug)]
pub(super) struct NotGiven {
  pub(super) at: Option<(usize, TextRange)>,
  pub(super) what: String,
}

/// What [`TyCheck::attributes_given_why`] gives: the attributes given, why each other one is not,
/// and why none is, where that is so.
pub(super) type AttributesGiven = (IndexMap<String, (Ty, bool)>, HashMap<String, NotGiven>, Option<NotGiven>);

#[derive(Clone)]
pub(super) struct ToCheckAsDeclared<'m> {
  def: &'m FunctionDef,
  id: usize,
  qualname: Vec<String>,
}

/// Whether `annotation` declares something that may be an iterator: `Iterable`, `Iterator` or
/// `Generator`, or one of several that is.
fn takes_any_iterable(annotation: &hir::Annotation) -> bool {
  match annotation {
    hir::Annotation::Generic(name, arguments) => match hir::last(name) {
      "Iterable" | "Iterator" | "Generator" => true,
      "Optional" | "Union" => arguments.iter().any(takes_any_iterable),
      _ => false,
    },
    hir::Annotation::Name(name) | hir::Annotation::Qualified(name) => {
      matches!(hir::last(name), "Iterable" | "Iterator" | "Generator")
    }
    hir::Annotation::Union(members) => members.iter().any(takes_any_iterable),
    _ => false,
  }
}

/// What an annotation says a value is, `declared`, where that is enough to say what the value
/// has: not that it can be called, or gone through, and nothing more.
fn usable(declared: Ty) -> Option<Ty> {
  match declared {
    Ty::External | Ty::Error | Ty::Iterable(_) | Ty::Iterator(_) => None,
    // One of several, one of them not known: it may be anything.
    Ty::Union(members) => members
      .into_iter()
      .map(usable)
      .collect::<Option<Vec<_>>>()
      .map(|members| Ty::Union(members.into())),
    declared => Some(declared),
  }
}

/// Said of a finding that rests on the standard library's stubs.
pub(super) const STDLIB_NOTE: &str = "this rests on typeshed's stubs for the standard library, \
  which may not list every name a module has at run time";

/// Said of an attribute an object or class of the standard library lacks.
pub(super) const STUB_CLASS_NOTE: &str = "this rests on typeshed's stub for the class, which may \
  not list every attribute its objects have at run time";

/// Said of a missing module of the standard library.
pub(super) const VERSIONS_NOTE: &str = "this rests on typeshed's list of the versions each \
  module of the standard library is in; a package installed in the environment may provide it";

/// Said of a finding that rests on how a standard library stub declares a function.
pub(super) const STUB_SIGNATURE_NOTE: &str = "this rests on what typeshed's stub for the standard \
  library declares, which Python does not enforce";

/// Said of what is found through a class given attributes under names that are not known.
pub(super) const SET_BY_NAME_NOTE: &str = "this goes through a class given attributes under \
  names that are not known, by its metaclass or `setattr`, which may have put something else \
  in place of what it defines; it rarely does";

/// Said of a `reveal_type` of an object that was handed to code that is not followed.
pub(super) const KEPT_REVEAL_NOTE: &str = "handed to code that is not followed, which may have \
  changed what it holds: it is taken to be of the class it was, as it rarely changes that";

/// Why a finding through a method of an object that was out of sight is not certain.
pub(super) const PERHAPS_HIDDEN_NOTE: &str = "the object was handed to code that is not followed, \
  or given attributes under names that are not known, which may have put something else in place \
  of the method; it rarely does";

/// Said of a call through `self` checked against a method of a class a metaclass makes.
pub(super) const METACLASS_NOTE: &str = "the class is made by a metaclass, which may put \
  something else in the method's place";

/// Why a call through `self` that the method does not take is a warning when code that is not
/// followed has had hold of the class.
pub(super) const HANDED_ON_NOTE: &str = "the class, or a subclass, was handed to code that is \
  not followed, which may put something else in the method's place";

/// Whether control continues past a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
  Next,
  /// Left through `return`, `raise`, `break` or `continue`.
  Exit,
}

/// A loop being inferred, and the runs of functions the current pass through it started.
struct LoopRuns {
  loop_id: u32,
  /// The activation of the run the loop is in.
  owner: u32,
  /// How many runs of each function (by its definition) the pass has started.
  started: HashMap<usize, u32>,
}

/// What a class or function of the program was before a definition check changed it (see
/// [`Undone::log`]).
enum Undo {
  Class {
    id: usize,
    opaque: bool,
    handed_on: bool,
    set_by_name: bool,
    why: Option<std::rc::Rc<crate::heap::GivenUp>>,
    attr_why: HashMap<String, std::rc::Rc<crate::heap::GivenUp>>,
    volatile: Vec<String>,
    patches: u32,
  },
  Function {
    id: usize,
    released: bool,
  },
  ReleasedAfterImport(usize),
  ImportedUnrun(usize),
}

/// Whether a `raise` statement raises `AttributeError`, which Python answers with
/// `__getattr__` when a read raises it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Raised {
  AttributeError,
  /// A builtin exception that is not `AttributeError` nor a class it inherits from.
  Other,
  /// Anything else: `Exception`, a class of the project's, a bare `raise`.
  Maybe,
}

/// Builtin exceptions that are not `AttributeError` and that it does not inherit from: a
/// `raise` of one is not answered by `__getattr__`.
const NOT_ATTRIBUTE_ERRORS: &[&str] = &[
  "ArithmeticError",
  "AssertionError",
  "EOFError",
  "ImportError",
  "IndexError",
  "IOError",
  "KeyError",
  "LookupError",
  "ModuleNotFoundError",
  "NameError",
  "NotImplementedError",
  "OSError",
  "OverflowError",
  "RecursionError",
  "RuntimeError",
  "StopIteration",
  "SystemExit",
  "TypeError",
  "UnicodeError",
  "ValueError",
  "ZeroDivisionError",
];

/// What the function being inferred has done across all of its paths so far.
#[derive(Default)]
struct FnCtx {
  /// Some path through the body has already returned or raised, so what comes next is not
  /// reached on every path.
  left_on_some_path: bool,
  /// Parameters whose constraints are being collected (empty when evaluating a call).
  params: Vec<String>,
  /// Join of the types returned so far.
  ret: Option<Ty>,
  /// Join of the types yielded so far.
  yields: Option<Ty>,
  /// Join, over the paths that returned so far, of the constraint each placed on each parameter.
  /// A parameter is only required to provide what every returning path used.
  constraints: Option<Vec<Ty>>,
  /// An unmodelled statement was seen; it may return or bind anything.
  saw_unsupported: bool,
  /// Join of the program state at each point the function returned: what it leaves behind.
  exit_state: Option<Scope>,
  /// The function whose body this is; `None` for a module.
  func: Option<usize>,
  /// Parameters the body sets an attribute or item on, or hands to code that may.
  mutated: HashSet<String>,
  /// Functions defined while this body ran.
  defined: Vec<usize>,
  /// Parameters whose requirements come, at least in part, from a standard library stub.
  stub_constrained: HashSet<String>,
  /// How deep in conditions the body began (see [`TyCheck::depth`]).
  began_at: u32,
  /// Where the body uses its parameters, in order.
  uses: Vec<uses::Use>,
  /// Parameters some path goes through to the end, and those some path goes through again
  /// after that (see `FunctionInfo::gone_again`).
  gone_through: HashSet<String>,
  gone_again: HashSet<String>,
  /// See `FunctionInfo::read_by_name`.
  read_by_name: Vec<(String, TextRange)>,
  /// What the body was given beyond its named parameters, when it runs for a call that is
  /// followed: the extra positional arguments and the extra keyword ones, which a call in it
  /// may hand on (see [`hir::Expr::ForwardingCall`]).
  given: Option<call::Handed>,
  /// What the tests so far asked about that is read anew each time (see
  /// [`TyCheck::asked_before`]).
  asked: Vec<ExprId>,
  /// The names given what a name bound only further on in the module gives (`made = Later()`), and what
  /// each is given (see [`TyCheck::note_late_read`]).
  late: Vec<(String, ExprId)>,
}

impl FnCtx {
  fn return_ty(&self) -> Ty {
    match &self.ret {
      Some(ret) if !self.saw_unsupported => ret.clone(),
      // No path returns (it always raises), or we cannot see every `return`.
      _ => Ty::External,
    }
  }
}

/// How far a module has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModuleState {
  NotStarted,
  /// Its body is being run; a module importing it now sees what it has defined so far.
  Running,
  Done,
}

/// What a dict of a class the standard library builds on `dict` has of its own (Library
/// Reference, `collections`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct DictKind {
  /// What its stub names its class (`collections.OrderedDict`); `None` where it may be of
  /// one of several.
  pub(super) class: Option<&'static str>,
  /// What a `defaultdict` calls for a key it does not hold.
  pub(super) factory: Option<Ty>,
}

impl DictKind {
  /// One object standing for two dicts: of a class if both are, a factory either may call.
  pub(super) fn join(&self, other: &DictKind) -> DictKind {
    DictKind {
      class: if self.class == other.class { self.class } else { None },
      factory: match (&self.factory, &other.factory) {
        (Some(one), Some(two)) => Some(one.join(two)),
        (one, two) => one.clone().or_else(|| two.clone()),
      },
    }
  }

  /// With every object it holds renamed.
  pub(super) fn rename_objects(&mut self, rename: &impl Fn(crate::ty::ObjId) -> crate::ty::ObjId) {
    if let Some(factory) = &mut self.factory {
      factory.rename_objects(rename);
    }
  }
}

/// What an expression gave where it was evaluated, for what reads it later in the same run.
struct Given {
  module: usize,
  activation: u32,
  expr: ExprId,
  ty: Ty,
  /// It was worked out from something taken on trust from an annotation.
  relied: bool,
}

pub struct TyCheck<'m> {
  /// Every module of the project.
  modules: &'m [Module],
  index: &'m ProjectIndex,
  /// The standard library's type stubs.
  pub(super) stdlib: crate::stubs::StdlibStubs,
  /// The version of Python the code is to run on.
  pub python: crate::stubs::PythonVersion,
  /// Some module of the program is Python 2 (it parses only as that): all its modules run on
  /// the one interpreter, so each of them runs on Python 2.
  program_python2: bool,
  /// What each attribute of a module of the standard library has been worked out to be.
  stub_values: std::cell::RefCell<HashMap<(String, String), Ty>>,
  states: Vec<ModuleState>,
  /// The module whose code is being inferred, and its index. Expression ids are this module's.
  module: &'m Module,
  current: usize,
  /// What has been found, per module.
  pub diagnostics: Vec<DiagnosticBundle>,
  declared: state::AsDeclared<'m>,
  /// Per module: the inferred signature of every function definition.
  pub signatures: Vec<Vec<Signature>>,
  /// Names of the classes and functions enclosing the definition being inferred.
  qualname: Vec<String>,
  pub(crate) functions: Vec<FuncInfo<'m>>,
  pub(crate) classes: Vec<ClassInfo>,
  /// Which functions the classes' attributes hold, worked out again for a class only once its
  /// attributes change: asked of every class, as [`TyCheck::may_reach_defined`] does after
  /// every run that defined a function, it is most of the work otherwise.
  held_by_classes: std::cell::RefCell<class_attrs::HeldByClasses>,
  /// State of the control-flow path being inferred.
  scope: Scope,
  /// Innermost last; `fn_stack[0]` is the module body.
  fn_stack: Vec<FnCtx>,
  ways_out: state::WaysOut<'m>,
  loops: state::Loops,
  /// The dicts, sets and lists `for` loops are going through, innermost last.
  iterating: Vec<Iterated>,
  raising: state::Raising,
  last_call: state::LastCall,
  remembering: state::Remembering,
  /// While the outermost call being evaluated runs, the count of tests of unknown outcome
  /// passed outside it: what a `try` around the call started from.
  outer_conditional: u32,
  usage: state::Usage,
  imports: state::Imports<'m>,
  /// What expressions of a decorated definition being run have given already (see
  /// [`TyCheck::evaluate_decorators`]): read again, each gives that.
  given: Vec<Given>,
  /// Expressions, by module, whose value is gone through to the end where they are written, by
  /// how they are written: if it is a generator, its body runs there, all of it (6.2.9.1).
  run_through: HashSet<(usize, ExprId)>,
  /// Generator expressions made and held in a name until the one place they can be gone
  /// through (see `hir::Comprehension::held_until`), by module, activation and that place:
  /// each with what its first iterable gave where it was written.
  held_generators: HashMap<(usize, u32, diagnostics::TextRange), (&'m hir::Comprehension, Option<Ty>)>,
  /// While the body of a generator expression that is not gone through at once is inferred:
  /// it runs later, if at all, when what it reads may hold something else.
  running_later: u32,
  /// The names of `sys.modules` the program has put values of its own under.
  modules_replaced: library::sys::ModulesReplaced,
  /// The dicts of a class the standard library builds on `dict` (`collections.defaultdict`,
  /// `collections.OrderedDict`), by object: their class, and what a `defaultdict` calls for a
  /// key it does not hold. Fixed when the dict is made; a dict not here is a `dict`.
  pub(super) dict_kinds: HashMap<crate::ty::ObjId, DictKind>,
  /// What `reversed(seq)` was last given, a tuple, and its items last first: a `for` statement
  /// whose iterator that call makes takes them in turn (see `TyCheck::infer_for`).
  pub(super) reversed_items: Option<(state::Place, Vec<Ty>)>,
  pub(crate) coroutines: state::Coroutines,
  /// The expression just inferred is known to be truthy or falsy, though its value is not.
  decided_truth: Option<(state::Place, bool)>,
  /// The attribute just read, in a definition, is one the object gets from its class, whose
  /// value there now would decide a test of it: what that value's truthiness is. The value is
  /// forgotten, since the body runs later, but only a change to the class can make it other.
  forgotten_truth: Option<(state::Place, bool)>,
  module_getattr: state::ModuleGetattr,
  following: state::Following,
  next_activation: u32,
  /// Greater than zero during a pass whose diagnostics a later pass will repeat.
  quiet: u32,
  /// The classes whose bodies are being inferred, innermost last.
  class_stack: Vec<usize>,
  /// Functions handed to code not followed that runs them only once every module is imported
  /// (see [`TyCheck::runs_after_import`]), to be released then.
  released_after_import: Vec<usize>,
  pub(crate) given_unseen: state::GivenUnseen,
  undo: state::Undone,
  /// Whether every module has run, and the tests with them.
  modules_done: bool,
  budget: state::Budget,
  defined: state::Defined,
  /// Each module's own state as its body left it, before anything else changed it.
  pristine: Vec<Option<ModuleSnapshot>>,
  /// Likewise the closure environments the modules' bodies made.
  made_closures: MadeClosures,
  /// The moments, while the current file is checked, at which a module's body finished:
  /// what it made is from then on to stay as it is. Starts with the moment the file began.
  marks: Vec<Mark>,
  /// The store at each of `marks`, to put back what a program's own code changed.
  mark_heaps: Vec<crate::heap::Heap>,
  run_again: state::RunAgain,
  programs: state::Programs,
  /// Above 0 while the runs in [`state::Imports::unseen_runs`] are made: nothing is reported from them.
  speculating: u32,
  /// Every class whose attributes have been looked up, in order; see [`FuncInfo::relied_on`].
  consulted: std::cell::RefCell<Vec<usize>>,
  /// Likewise, the functions whose requirements were taken on.
  consulted_functions: std::cell::RefCell<Vec<usize>>,
  relied: state::Relied,
  /// How many tests of unknown outcome, loop bodies and definitions the point being inferred
  /// is inside, counted from the call being evaluated: zero where it is reached however the
  /// call goes.
  conditional: u32,
  /// Where `fn_stack` stood when the outermost call being evaluated was entered.
  call_base: usize,
  /// How many branches deep the point being inferred is in ones that only a change to a class
  /// can make run (see `forgotten_truth`): what fails there is not counted against a call as
  /// what may fail.
  speculative: u32,
  /// The classes being made by a metaclass that is followed, innermost last: what
  /// `type.__new__` gives while it runs.
  making_class: Vec<metaclass::Making>,
  /// A test method (or its `setUp`) is being run, as unittest runs it once its module is
  /// imported: the call gets [`TEST_BUDGET`].
  running_test: bool,
  /// A test is being narrowed by because a name tested holds what it gave (see
  /// [`crate::scope::HeldTest`]): what the objects it reads hold may have changed since.
  pub(super) narrowing_held: bool,
  /// Where a test that stops at an item deciding it (`x in it`, `any(it)`) read a variable
  /// holding an iterator not gone through to the end before: a test of it that finds it
  /// decided takes that pass back (see `TyCheck::pass_unless_decided`).
  pub(super) partial_passes: Vec<(usize, ExprId)>,
  /// How many comparisons of values held in collections are under way, one inside another
  /// (see `TyCheck::matches_member`): past a limit the answer is not known, as Python's is a
  /// `RecursionError` for two collections that each hold themselves.
  comparing: u32,
  /// Running the `setUp` of a test class, which has a budget of its own (`SETUP_BUDGET`).
  pub(super) setting_up: bool,
  /// Calls made through `self` in methods, to be checked when every class is known.
  self_calls: Vec<call::SelfCall<'m>>,
  /// Calls to check for swapped arguments when every class and module is known.
  late_calls: Vec<call::LateCall<'m>>,
  /// What function bodies read of names bound only further on (see [`TyCheck::note_late_read`]).
  late_reads: Vec<call::LateRead>,
  collected: state::Collected,
  /// Each function as its `def` last made it, for what refers to it by its id alone (a
  /// property's setter, read as `fset`).
  function_values: HashMap<crate::FuncId, Ty>,
  /// Functions that have been looked up through a class rather than an object: what they
  /// are called on need not be an instance of the class.
  pub(super) unbound: std::cell::RefCell<HashSet<usize>>,
  /// Where a method, called and followed, read an attribute of the object it was called on and
  /// the read was not found to fail: the module, and where the attribute's name ends. The object
  /// had it, or it is not known whether it did.
  pub(super) answered_on_self: HashSet<(usize, TextSize)>,
  /// The text of each module.
  pub(super) sources: &'m [String],
  /// See [`TyCheck::nothing_has`]: what was found of each name asked about.
  known_nowhere: std::cell::RefCell<HashMap<String, bool>>,
  pub(crate) names: state::Names,
  pub(crate) assigned: state::Assigned,
  /// The file nothing imports that is being run, if one is.
  pub(super) entry: Option<usize>,
  /// What builtin functions (under no class) and methods of builtin classes take, as they are asked
  /// for (see [`TyCheck::builtin_rejects`]).
  builtin_signatures: std::cell::RefCell<HashMap<&'static str, HashMap<String, Option<call::Signatures>>>>,
  /// How many type aliases deep the annotation being resolved is (see
  /// [`TyCheck::resolve_alias`]).
  alias_depth: std::cell::Cell<u32>,
  /// What [`TyCheck::type_alias`] found, by module and name.
  type_aliases_found: std::cell::RefCell<HashMap<(usize, String), Option<AliasAt>>>,
  why: state::Why,
  /// Functions waiting to be released; see [`TyCheck::release_function`].
  release_queue: Vec<usize>,
  releasing: bool,
  /// The functions handed to code not followed since the call that may be put back started.
  released_in_call: Vec<usize>,
  /// The summary of each function body, by its definition, once worked out; `None` for one
  /// that has none.
  summaries: HashMap<usize, Option<std::rc::Rc<summary::Summary>>>,
  /// Summaries applied lately, by function; see [`TyCheck::apply_summary`].
  summary_cache: HashMap<usize, Vec<summary::Applied>>,
}

/// How many statements one piece of work may infer before the checker gives up on it. Loops are
/// inferred several times over, and a call re-infers its callee, so nesting multiplies; without
/// a limit, some real code takes effectively forever.
pub(crate) const MODULE_STATEMENT_BUDGET: u64 = 2_000_000;
/// How many types a value may be made of before the checker stops tracking it.
const MAX_TYPE_SIZE: usize = 1_000;
/// For inferring one function definition.
const DEFINITION_BUDGET: u64 = 100_000;

/// How many statements the definitions of one file may be inferred with between them before
/// each further one gets only [`SPENT_DEFINITION_BUDGET`].
const FILE_DEFINITION_BUDGET: u64 = 300_000;

/// What a definition gets once its file has used [`FILE_DEFINITION_BUDGET`].
const SPENT_DEFINITION_BUDGET: u64 = 2_000;
/// For evaluating one call made from code that is itself not being evaluated for a call.
pub(crate) const CALL_BUDGET: u64 = 10_000;
/// For evaluating one call the code of a module makes as it runs, which it does once and with what is
/// there: a program making the tables of its models needs some 50,000, and one saving an object whose key
/// is not known, by an `INSERT` or an `UPDATE`, some 120,000.
pub(crate) const RUN_BUDGET: u64 = 200_000;
/// How much more than [`CALL_BUDGET`] each those calls may take between them, in the whole program: then
/// each gets that and no more. A decorator applied hundreds of times would take it each time.
pub(crate) const RUNS_BUDGET: u64 = 500_000;
/// The same while a body is gone through once more with its parameters as they are declared. That
/// finds only warnings, mostly in the body itself.
pub(crate) const DECLARED_CALL_BUDGET: u64 = 500;

/// For running one test method as unittest does (see `unittest.rs`). A test builds what it
/// checks and then hands it to the project's code, which renders, saves or compares it through
/// calls inside one another: far more than one call is given (peewee's `UPDATE ... FROM`
/// rendering needs some 100,000).
pub(crate) const TEST_BUDGET: u64 = 10_000;

/// For running the `setUp` of a test class, once for all its tests. It sets up what each test
/// needs, which can be much (peewee's `ModelTestCase.setUp` drops and creates the tables of the
/// models a test requires: some 750 calls for two), and is done once rather than for each.
pub(crate) const SETUP_BUDGET: u64 = 200_000;

/// Statements the metaclass's `__new__` may take to make one class. It runs once for each
/// class, and goes through what the class and its bases hold one by one (peewee's options).
pub(crate) const METACLASS_BUDGET: u64 = 100_000;

/// The functions that run through what a class holds as `attr`: a method, what a descriptor
/// holds (a property's getter, setter and deleter, a static or class method's function), and
/// each of several it may be.
fn run_through(attr: &Ty, functions: &mut Vec<usize>) {
  match attr {
    Ty::Function { id, .. } => functions.push(*id),
    Ty::Descriptor(kind, function) => {
      if let Ty::Function { id, .. } = &**function {
        functions.push(*id);
      }
      if let DescriptorKind::Property(setter, deleter) = kind {
        functions.extend(setter.function().into_iter().chain(deleter.function()));
      }
    }
    Ty::Union(members) => {
      for member in members {
        run_through(member, functions);
      }
    }
    _ => {}
  }
}

/// The classes of `typing` that say what an object is, a file, rather than what may be done with
/// whatever has some methods.
const IO_CLASSES: &[&str] = &["IO", "TextIO", "BinaryIO"];

fn is_property(held: &Ty) -> bool {
  matches!(held, Ty::Descriptor(DescriptorKind::Property(..), _))
}

/// How far a property's getter is followed, in statements, where the object it is read from is
/// one of several (see `TyCheck::read_from_each`). A call made inside another costs 100 of them
/// (`call::NESTED_CALL_COST`): enough for a getter that makes what it gives the first time it is
/// asked, through a few calls, and not for one that goes down all its object holds.
const GETTER_BUDGET: u64 = 2_000;

impl<'m> TyCheck<'m> {
  /// A checker for the project's modules; `index` names them in the same order.
  pub fn new(modules: &'m [Module], index: &'m ProjectIndex) -> Self {
    let count = modules.len();
    // An object handed to code that is not followed is still of its class, unless the project
    // assigns `__class__` somewhere (see `Heap::lose`).
    crate::heap::set_classes_may_change(
      modules.iter().any(|module| module.assigned_attributes.iter().any(|attr| attr == "__class__")),
    );
    Self {
      modules,
      index,
      stdlib: Default::default(),
      python: crate::stubs::newest_python(),
      program_python2: modules.iter().any(|module| module.python2),
      stub_values: Default::default(),
      states: vec![ModuleState::NotStarted; count],
      module: &modules[0],
      current: 0,
      diagnostics: vec![DiagnosticBundle::default(); count],
      declared: state::AsDeclared {
        found: vec![Vec::new(); count],
        stores_not_on_self: {
          let mut stores: HashMap<String, Vec<(usize, Option<TextSize>)>> = HashMap::default();
          for (index, module) in modules.iter().enumerate() {
            for (attr, at) in &module.attribute_sites_not_on_self {
              stores.entry(attr.clone()).or_default().push((index, *at));
            }
          }
          stores
        },
        ..Default::default()
      },
      signatures: vec![Vec::new(); count],
      qualname: Vec::new(),
      functions: Vec::new(),
      classes: Vec::new(),
      held_by_classes: Default::default(),
      scope: Scope::default(),
      fn_stack: Vec::new(),
      ways_out: Default::default(),
      loops: Default::default(),
      iterating: Vec::new(),
      raising: Default::default(),
      last_call: state::LastCall {
        skipped_because: "it could not be followed",
        returned: true,
        ..Default::default()
      },
      remembering: Default::default(),
      outer_conditional: 0,
      usage: Default::default(),
      imports: state::Imports {
        runs: vec![None; count],
        ..Default::default()
      },
      given: Vec::new(),
      run_through: HashSet::default(),
      held_generators: HashMap::default(),
      running_later: 0,
      modules_replaced: Default::default(),
      dict_kinds: HashMap::default(),
      reversed_items: None,
      coroutines: state::Coroutines {
        any: modules.iter().any(|module| module.defines_coroutines),
        ..Default::default()
      },
      decided_truth: None,
      forgotten_truth: None,
      module_getattr: Default::default(),
      following: Default::default(),
      // A module's frame has the module's index as its activation.
      next_activation: count as u32,
      quiet: 0,
      class_stack: Vec::new(),
      released_after_import: Vec::new(),
      given_unseen: Default::default(),
      undo: Default::default(),
      modules_done: false,
      budget: state::Budget {
        fuel: MODULE_STATEMENT_BUDGET,
        for_runs: RUNS_BUDGET,
        ..Default::default()
      },
      defined: Default::default(),
      pristine: (0..count).map(|_| None).collect(),
      made_closures: MadeClosures::default(),
      marks: Vec::new(),
      mark_heaps: Vec::new(),
      run_again: Default::default(),
      programs: Default::default(),
      speculating: 0,
      consulted: std::cell::RefCell::new(Vec::new()),
      consulted_functions: std::cell::RefCell::new(Vec::new()),
      relied: Default::default(),
      conditional: 0,
      call_base: 0,
      speculative: 0,
      making_class: Vec::new(),
      running_test: false,
      narrowing_held: false,
      partial_passes: Vec::new(),
      comparing: 0,
      setting_up: false,
      self_calls: Vec::new(),
      late_calls: Vec::new(),
      late_reads: Vec::new(),
      collected: Default::default(),
      function_values: HashMap::default(),
      unbound: std::cell::RefCell::new(HashSet::default()),
      answered_on_self: HashSet::default(),
      sources: &[],
      known_nowhere: Default::default(),
      names: state::Names {
        star_shadowed: vec![Vec::new(); modules.len()],
        unchanged: unchanged_collections(modules),
        steady: steady_names(modules, index),
        only_values: Default::default(),
        type_only: (0..count).map(|_| std::cell::OnceCell::new()).collect(),
        attributes_read: vec![std::cell::OnceCell::new(); count],
        outcomes: modules
          .iter()
          .enumerate()
          .flat_map(|(id, module)| module.names.unresolved.iter().map(move |read| (id, read)))
          .flat_map(|(id, read)| read.under.iter().map(move |(test, _)| ((id, *test), [false; 2])))
          .collect(),
        probed: modules
          .iter()
          .flat_map(|module| module.names.probed_attributes.iter().cloned())
          .collect(),
        ..Default::default()
      },
      assigned: state::Assigned {
        anywhere: modules
          .iter()
          .flat_map(|module| module.assigned_attributes.iter().cloned())
          .collect(),
        not_on_self: modules
          .iter()
          .flat_map(|module| module.assigned_attributes_not_on_self.iter().cloned())
          .collect(),
        special_in_strings: modules.iter().flat_map(special_in_strings).collect(),
        on_self_outside_methods: modules
          .iter()
          .flat_map(|module| module.assigned_on_self_outside_methods.iter().cloned())
          .collect(),
        literals: assigned_literals(modules),
        class_reassigned: modules.iter().any(|module| {
          module
            .assigned_attributes
            .iter()
            .any(|attr| attr == "__class__")
        }),
        ..Default::default()
      },
      entry: None,
      builtin_signatures: Default::default(),
      alias_depth: std::cell::Cell::new(0),
      type_aliases_found: Default::default(),
      why: Default::default(),
      release_queue: Vec::new(),
      releasing: false,
      released_in_call: Vec::new(),
      summaries: HashMap::default(),
      summary_cache: HashMap::default(),
    }
  }

  /// Types of the module-level bindings of module `id`, in definition order.
  pub fn globals(&self, id: usize) -> IndexMap<String, Ty> {
    let mut variables = self.scope.module_variables(id);
    for ty in variables.values_mut() {
      *ty = self.scope.heap.detach(ty);
    }
    variables
  }

  /// The path of the file function `func` is defined in, if that is not the module being
  /// checked: where a diagnostic's label about the function has to point.
  fn file_of(&self, func: usize) -> Option<String> {
    let module = self.functions[func].module;
    (module != self.current).then(|| self.index.paths[module].clone())
  }

  /// Whether what raises here, as a failure `rule` is about (certainly, if `certain`), is
  /// caught by a handler around it: when it certainly is, the path goes no further than that
  /// handler.
  fn raises_into_handler(&mut self, rule: Rule, certain: bool) -> bool {
    let Some(index) = self
      .raising
      .catching
      .iter()
      .rposition(|frame| frame.catches.catches(rule))
    else {
      return false;
    };
    if certain && self.raising.caught.is_none() && self.reached_from(&self.raising.catching[index]) {
      self.raising.caught = Some(index);
    }
    true
  }

  /// Reports a diagnostic, unless a call is being evaluated: the definition-site pass already
  /// reported whatever the body gets wrong regardless of its arguments.
  fn report(&mut self, diagnostic: Diagnostic) {
    let raises = diagnostic.rule;
    self.report_raising(diagnostic, raises);
  }

  /// [`TyCheck::report`] for what raises as a failure `raises` is about does, where the rule reported may
  /// be about more than one exception.
  fn report_raising(&mut self, mut diagnostic: Diagnostic, raises: Rule) {
    // Nor what comes after an expression that raised.
    if self.quiet > 0 || self.speculating > 0 || self.raising.stopped.is_some() {
      return;
    }

    // Python raises here, into a handler written to catch it; or may, for a warning. When it
    // certainly does, the path goes no further than that handler.
    if self.raises_into_handler(raises, diagnostic.is_error()) {
      // A call written here that cannot take its arguments raises `TypeError` all the same: the
      // handler swallows a mistake in the code, which is rarely what it is there for (it is,
      // where it tells which version of a library is installed). A warning.
      // So does a format that does not fit its values.
      let wrong_call = matches!(
        diagnostic.rule.problem(),
        Rule::Arity | Rule::MissingArgument | Rule::KeywordArgument | Rule::BadFormat
      );
      if !wrong_call || self.following.depth > 0 {
        return;
      }
      diagnostic = diagnostic.unproven(
        "a handler here catches the `TypeError` this raises, and the code goes on there",
      );
    }
    if diagnostic.is_error()
      && let Some(note) = self.relied.note
    {
      diagnostic = diagnostic.unproven(note);
    }
    if diagnostic.is_error()
      && self.following.depth == 0
      && let Some(note) = self.relied.on_unseen.get()
    {
      diagnostic = diagnostic.unproven(note);
    }
    // Found using a type that was taken on trust: it holds if the annotation does.
    if diagnostic.is_error() && self.relied.on_declared.get() && !self.relied.whatever_it_is {
      diagnostic = diagnostic.unproven_by_types(self.declared_note());
    }
    if self.following.depth == 0 {
      // Once for each place: a module run again where it is next imported, after a call it
      // first ran in was put back (see `TyCheck::put_back_scope`), finds again what it found.
      if !self.diagnostics[self.current].items.contains(&diagnostic) {
        self.diagnostics[self.current].push(diagnostic);
      }
      return;
    }
    // Inside a call being evaluated for its arguments. The definition was checked on its
    // own, so what is wrong whatever the arguments is already reported; this is wrong for
    // these ones. It is kept for the call that is being evaluated if it is certain: reached
    // on every path through the functions called.
    let already = self.diagnostics[self.current]
      .items
      .iter()
      .any(|reported| reported.span == diagnostic.span && reported.rule.problem() == diagnostic.rule.problem());
    if diagnostic.is_error() && !already {
      if self.reached_on_every_path() {
        let diagnostic = self.with_way(diagnostic, "raised here");
        self.following.failures.push((self.current, diagnostic));
      } else if !self.relied.missing_for_now
        && self.speculative == 0
        // A key looked up on some paths only: which paths are taken is often decided by a
        // test of what the dict is (`isinstance(seq, Sequence)`), which is not known.
        && diagnostic.rule != Rule::MissingKey
      {
        let diagnostic = self.with_way(diagnostic, "raised here, on some paths");
        self.following.may_fail.push((self.current, diagnostic));
      }
    }
  }

  /// How deep in conditions the point being inferred is, counting those around the outermost
  /// call being evaluated, which `conditional` does not while its arguments are.
  pub(super) fn depth(&self) -> u32 {
    self.conditional + self.outer_conditional
  }

  /// Whether the point being inferred is reached however the call being evaluated goes: no
  /// test of unknown outcome has been passed, and no path has left any function on the way.
  fn reached_on_every_path(&self) -> bool {
    self.conditional == 0
      && self.fn_stack[self.call_base.min(self.fn_stack.len())..]
        .iter()
        .all(|ctx| !ctx.left_on_some_path)
  }

  /// Whether the point being inferred is reached on every path from the start of the body of
  /// `frame`: no test of unknown outcome passed since, and no function called since left on
  /// some path.
  fn reached_from(&self, frame: &CatchFrame) -> bool {
    let callees = self.fn_stack[frame.fn_depth.min(self.fn_stack.len())..]
      .iter()
      .all(|ctx| !ctx.left_on_some_path);
    if frame.call_depth == 0 && self.following.depth > 0 {
      // The count was set aside when the call began.
      self.outer_conditional == frame.conditional && self.reached_on_every_path() && callees
    } else {
      self.conditional == frame.conditional && callees
    }
  }

  /// Records that a path leaves the function being inferred here, if it is one of several.
  /// The path raises here.
  /// Whether an expression of the statement being run raised. The statement ends where it did, and
  /// whatever was worked out as if it went on did not happen.
  fn raised(&mut self) -> bool {
    let Some(stopped) = self.raising.stopped.take() else {
      return false;
    };
    self.scope = *stopped;
    crate::heap::unhold(self.raising.stopped_held);
    self.raise_here();
    true
  }

  fn raise_here(&mut self) {
    // A path that raises does not complete, so it says nothing about what callers must
    // provide for the function to work.
    self.leave_on_some_path();
    self.abandon();
    // Any `finally` around it runs, unless a handler catches what is raised first.
    for (_, entries) in &mut self.ways_out.finally_entries {
      entries.push(self.scope.clone());
    }
  }

  fn leave_on_some_path(&mut self) {
    if self.conditional > 0
      && let Some(ctx) = self.fn_stack.last_mut()
    {
      ctx.left_on_some_path = true;
    }
  }

  /// Whether the module being checked runs on Python 2: the version asked for is, or some module
  /// of the program parses only as Python 2, and every module of a program runs on one
  /// interpreter.
  pub(super) fn on_python2(&self) -> bool {
    self.python.0 < 3 || self.module.python2 || self.program_python2
  }

  fn error(&mut self, rule: Rule, message: String, span: TextRange) {
    self.report(Diagnostic::new(rule, message, span));
  }

  /// Notes what the statement `expr` gave, `ty`, which nothing keeps: a coroutine made by the
  /// statement itself is never awaited.
  fn note_dropped(&mut self, expr: ExprId, ty: &Ty) {
    if !matches!(
      self.module.exprs[expr],
      Expr::Call { .. } | Expr::ForwardingCall { .. } | Expr::UnpackingCall { .. }
    ) {
      return;
    }
    let at = (self.current, expr);
    match self.coroutines.made.take() {
      Some((module, call, function)) if (module, call) == at && ty.is_coroutine() => {
        self.coroutines.calls_dropped.entry(at).or_insert(Some(function));
      }
      // Which function it calls may be known once everything has run.
      _ if *ty == Ty::External && self.coroutines.any => {
        self.coroutines.calls_not_known.insert(at);
      }
      _ if matches!(ty, Ty::External | Ty::Error | Ty::Never) => {}
      _ if self.coroutines.any => {
        self.coroutines.calls_dropped.insert(at, None);
      }
      _ => {}
    }
  }

  /// The call at `expr`, in module `module`, was found to call function `id` once everything had
  /// run: where it is a statement, a coroutine it makes is dropped (see
  /// [`TyCheck::note_dropped`]).
  pub(super) fn note_dropped_late(&mut self, module: usize, expr: ExprId, id: usize) {
    if self.coroutines.calls_not_known.contains(&(module, expr)) {
      let name = self.def(id).name.clone();
      self.coroutines.calls_dropped.entry((module, expr)).or_insert(Some(name));
    }
  }

  fn infer_block(&mut self, mut stmts: &'m [Stmt]) -> Flow {
    while !stmts.is_empty() {
      let (count, flow) = match self.infer_asking_again(stmts) {
        Some(followed) => followed,
        None => (1, self.infer_statements(&stmts[..1])),
      };
      if flow == Flow::Exit {
        return Flow::Exit;
      }
      stmts = &stmts[count..];
    }
    Flow::Next
  }

  /// Follows `stmts`, one after the other.
  fn infer_statements(&mut self, stmts: &'m [Stmt]) -> Flow {
    for stmt in stmts {
      self.last_call.unfollowed = false;
      // Whatever follows is unreachable on this path: it has left, or raised into a handler.
      if self.raising.stopped.is_some() || self.infer_stmt(stmt) == Flow::Exit || self.raising.caught.is_some() {
        return Flow::Exit;
      }
    }
    Flow::Next
  }

  /// Runs `work` with at most `budget` statements, or what is left of the current budget if
  /// that is less and `shared` is set (so the work also counts against whatever it is part of).
  /// Returns the result and whether the budget ran out, in which case the result is whatever
  /// was reached and must not be relied on.
  pub(super) fn with_budget<T>(
    &mut self,
    budget: u64,
    shared: bool,
    work: impl FnOnce(&mut Self) -> T,
  ) -> (T, bool) {
    let outer = self.budget.fuel;
    let limit = if shared { budget.min(outer) } else { budget };
    self.budget.fuel = limit;
    let result = work(self);
    let ran_out = self.budget.exhausted;
    let used = limit - self.budget.fuel;
    self.budget.fuel = if shared { outer - used } else { outer };
    // Still exhausted only if it was the enclosing budget that ran out.
    self.budget.exhausted = shared && ran_out && self.budget.fuel == 0;
    (result, ran_out)
  }

  fn infer_stmt(&mut self, stmt: &'m Stmt) -> Flow {
    // What a statement inside an expression (in a called function) relies on is its own
    // affair, and so is what this one does.
    let outside = self.relied.on_declared.replace(false);
    let unseen_outside = self.relied.on_unseen.replace(None);
    if self.following.depth == 0 {
      // Left by a call nothing was waiting to report for (a decorator, a dunder).
      self.following.failures.clear();
      self.following.may_fail.clear();
    }
    let recording = self.recording_try_states();
    let started = recording.then(|| {
      (
        self.scope.clone(),
        self.raising.bodies_followed,
        self.raising.bodies_attributed,
        self.raising.seen,
      )
    });
    if started.is_some() {
      crate::heap::holding();
    }
    let outer_in_try = match &started {
      Some(_) => std::mem::replace(&mut self.raising.in_try_statement, true),
      None => self.raising.in_try_statement,
    };
    // A class or function statement runs code (a metaclass, decorators) that nothing else
    // places: it is reached through the statement, at the name it binds.
    let site = match stmt {
      Stmt::ClassDef(def) => crate::heap::note_site(self.current, def.name_span),
      Stmt::FunctionDef(def) => crate::heap::note_site(self.current, def.name_span),
      _ => None,
    };
    let began = Some((self.depth(), self.scope.current_frame().activation));
    let outer_began = std::mem::replace(&mut self.raising.statement_began, began);
    let mut flow = self.infer_statement(stmt);
    self.raising.statement_began = outer_began;
    if self.raised() {
      flow = Flow::Exit;
    }
    crate::heap::restore_site(site);
    self.raising.in_try_statement = outer_in_try;
    if let Some(started) = started {
      self.record_try_state(started);
    }
    // What a finalizer raises is not passed on: Python prints it and goes on (3.3.1).
    let raises = self.raising.seen;
    // `__del__` runs when the last reference to an object goes, which any statement may be.
    // A method of a class of a module sees only its object and what its names reach. Once it
    // has run unseen, every object those reach is lost for good, and nothing written to one
    // since is kept: run again, it does nothing more unless one of its names, a module or
    // closure variable or a class attribute, has been given something else.
    // One that forgot an object only because it may be one of those, without losing it, may
    // forget it again once it is written: then the objects must be as they were too.
    let finalized = self.collected.finalized.as_ref().is_some_and(|(count, forgot, left)| {
      *count == self.collected.finalizers.len()
        && self.collected.finalizers.iter().all(|id| self.functions[*id].home_is_module)
        && self.scope.globals_unchanged_since(left)
        && (!forgot || self.scope.heap.state_mark() == left.heap.state_mark())
    });
    if !self.collected.finalizers.is_empty() && !finalized {
      let forgotten = crate::heap::objects_forgotten();
      for finalizer in self.collected.finalizers.clone() {
        self.run_unseen(finalizer);
      }
      let forgot = crate::heap::objects_forgotten() != forgotten;
      self.collected.finalized = Some((self.collected.finalizers.len(), forgot, Box::new(self.scope.clone())));
    }
    // So does what `weakref.finalize` was given.
    for (at, (hook, args)) in self.collected.hooks.clone().into_iter().enumerate() {
      // One that changes only objects, on the store it last left: nothing to do. One that binds
      // names does not leave its mark on the store.
      let objects_only = self.def(hook).rebinds.is_empty() && self.functions[hook].effects.is_empty();
      if objects_only && self.collected.hooks_left[at] == self.scope.heap.state_mark() {
        continue;
      }
      self.run_collection_hook(hook, &args);
      self.collected.hooks_left[at] = self.scope.heap.state_mark();
    }
    self.raising.seen = raises;
    self.relied.on_declared.set(outside);
    // Inside a call being followed, what this statement went through is what the call does:
    // the call's failure, reported where it is made, rests on it.
    let unseen = self.relied.on_unseen.get().filter(|_| self.following.depth > 0);
    self.relied.on_unseen.set(unseen_outside.or(unseen));
    flow
  }

  /// `func`, handed `args`, is to be called once an object is collected, or at exit
  /// (`weakref.finalize`): at a time not known, from now on. What it may do is done now, and
  /// again after each statement (see [`Self::run_collection_hook`]). A function of the project,
  /// or a method of one bound to an object; anything else, and what it is handed, is handed to
  /// code not followed.
  pub(super) fn collection_hook(&mut self, func: &Ty, args: &[Ty]) {
    let (id, args) = match func {
      Ty::Function { id, .. } => (*id, args.to_vec()),
      Ty::BoundMethod { receiver, function } => match &**function {
        Ty::Function { id, .. } => (*id, std::iter::once((**receiver).clone()).chain(args.iter().cloned()).collect()),
        _ => return self.escape_all(&[func.clone()].into_iter().chain(args.iter().cloned()).collect::<Vec<_>>()),
      },
      _ => {
        let all: Vec<Ty> = std::iter::once(func.clone()).chain(args.iter().cloned()).collect();
        for value in &all {
          self.escape(value);
        }
        return;
      }
    };
    self.run_collection_hook(id, &args);
    if self.scope.is_forgetting() {
      return;
    }
    // One function is kept once, handed any of what it was: a decorator may set it on each function it
    // is given, hundreds of times.
    let mark = self.scope.heap.state_mark();
    let same = |(other, given): &(usize, Vec<Ty>)| *other == id && given.len() == args.len();
    match self.collected.hooks.iter().position(same) {
      Some(at) => {
        let given = &mut self.collected.hooks[at].1;
        let either: Vec<Ty> = given.iter().zip(&args).map(|(one, other)| one.join(other)).collect();
        if *given != either {
          *given = either;
          // It is yet to run handed the others here.
          self.collected.hooks_left[at] = usize::MAX;
        }
      }
      None => {
        self.collected.hooks.push((id, args));
        self.collected.hooks_left.push(mark);
      }
    }
  }

  /// What function `id`, handed `args`, may do where it may run without being followed, as
  /// its summary says: done, as what may have happened. With no summary to go on, it runs as
  /// code not followed, handed `args`.
  fn run_collection_hook(&mut self, id: usize, args: &[Ty]) {
    if self.apply_summary(id, args.to_vec(), &[], &[]).is_none() {
      self.run_unseen(id);
      for arg in args {
        self.escape(arg);
      }
    }
  }

  /// Whether a statement here is one of a `try` body's, at the `try`'s own level (not in a
  /// function it calls, nor a class body in it), whose handler may start from where it is.
  fn recording_try_states(&self) -> bool {
    let (fn_depth, call_depth, frames) =
      (self.fn_stack.len(), self.following.depth, self.scope.frame_count());
    self.raising.try_states.iter().any(|recorded| {
      recorded.states.is_some()
        && recorded.at == (fn_depth, call_depth, frames)
    })
  }

  /// Records, for each `try` around this statement at its level, the states a handler may start
  /// from if what this statement does raises: where the statement began, and where it ended.
  /// Raising part way through a statement that followed no function body leaves each object it
  /// changed as it was or as it is now, its stores being its own, one each. One that followed a
  /// body may be left between any two of the body's stores, each done whole or not at all
  /// (8.4): each object stored to holds what it held at some moment of the statement, which
  /// `held` keeps. When too many stores were made to keep, what it changed is not known.
  ///
  /// For a `try` whose handlers catch only `ImportError`, only a statement that may have raised
  /// it is recorded (see [`Raises`]), and where it ended too: the state at its end is where the
  /// next statement begins, which is not recorded unless that one may raise.
  fn record_try_state(
    &mut self,
    (start, followed, attributed, raises): (Scope, u64, u64, Raises),
  ) {
    let may_raise_import = self.raising.seen != raises;
    // What this statement followed that no statement inside it is down for.
    let own = (self.raising.bodies_followed - followed) - (self.raising.bodies_attributed - attributed);
    self.raising.bodies_attributed += own;
    let part_way = match own > 0 {
      true => {
        let held = crate::heap::held_since();
        let mut state = self.scope.clone();
        let classes = &self.classes;
        state.widen_to_held(&start, &held, |class, attr| classes[class].attrs.get(attr).cloned());
        Some(state)
      }
      false => {
        crate::heap::drop_held();
        None
      }
    };
    let at = (self.fn_stack.len(), self.following.depth, self.scope.frame_count());
    for recorded in &mut self.raising.try_states {
      if recorded.at != at {
        continue;
      }
      let import_only = recorded.import_only;
      if import_only && !may_raise_import {
        continue;
      }
      let Some(states) = &mut recorded.states else {
        continue;
      };
      if states.len() + 3 > MAX_TRY_STATES {
        recorded.states = None;
        continue;
      }
      states.push(start.clone());
      if let Some(part_way) = &part_way {
        states.push(part_way.clone());
      }
      if import_only {
        states.push(self.scope.clone());
      }
    }
  }

  fn infer_statement(&mut self, stmt: &'m Stmt) -> Flow {
    if self.budget.exhausted {
      return Flow::Exit;
    }
    self.budget.work += 1;
    self.settle();
    match self.budget.fuel.checked_sub(1) {
      Some(left) => self.budget.fuel = left,
      None => {
        self.budget.exhausted = true;
        return Flow::Exit;
      }
    }
    match stmt {
      // `target op= operand` on an object that changes in place.
      Stmt::Assign {
        target,
        value,
        augmented: true,
        ..
      } if self.assign_in_place(target, *value) => {}
      Stmt::Assign {
        target: AssignTarget::Attribute { object, attr },
        value,
        augmented: false,
        annotation: None,
      } if attr == "__dict__" && self.copy_instance_dict(*object, *value) => {}
      Stmt::Assign {
        target,
        value,
        augmented,
        annotation,
      } => return self.infer_assign(target, *value, *augmented, annotation.as_ref()),
      Stmt::FunctionDef(def) => return self.infer_def_statement(def),
      Stmt::ClassDef(def) => return self.infer_class_def(def),
      Stmt::Return { value } => return self.infer_return(*value),
      Stmt::Raise { value, asserted } => return self.infer_raise(*value, *asserted),
      Stmt::Try {
        body,
        binds,
        handlers,
        orelse,
        finalbody,
      } => return self.infer_try(body, binds, handlers, orelse, finalbody),
      Stmt::With {
        is_async,
        items,
        body,
        binds,
      } => return self.infer_with(*is_async, items, body, binds),
      Stmt::If { test, body, orelse } => return self.infer_if(*test, body, orelse),
      Stmt::While { test, body, orelse } => return self.infer_while(*test, body, orelse),
      Stmt::For {
        target,
        iter,
        body,
        orelse,
      } => return self.infer_for(target, *iter, body, orelse),
      Stmt::Match { subject, held, cases } => return self.infer_match(*subject, held.as_deref(), cases),
      Stmt::Break | Stmt::Continue => return self.leave_round(matches!(stmt, Stmt::Break)),
      Stmt::Pass => {}
      Stmt::Declare { target, annotation } => self.declare_attribute(target, annotation),
      Stmt::Import(aliases) => {
        // A module it imports raised as it ran: so does the statement (5.4.1, 7.11).
        if self.infer_import(aliases) {
          self.raise_here();
          return Flow::Exit;
        }
      }
      Stmt::ImportFrom {
        level,
        module,
        names,
      } => {
        if self.infer_import_from(*level, module.as_deref(), names) {
          self.raise_here();
          return Flow::Exit;
        }
      }
      Stmt::Global(names) => self.scope.declare(names, Declared::Global),
      Stmt::Nonlocal(names) => self.scope.declare(names, Declared::Nonlocal),
      Stmt::Delete(targets) => self.infer_delete(targets),
      Stmt::Expr(expr) => return self.infer_expression_statement(*expr),
      Stmt::Unsupported {
        binds,
        mutates,
        globals,
        nonlocals,
        reads,
        calls,
        operands,
        returns,
        ..
      } => {
        self.scope.declare(globals, Declared::Global);
        self.scope.declare(nonlocals, Declared::Nonlocal);
        if let Some(ctx) = self.fn_stack.last_mut() {
          ctx.saw_unsupported = true;
        }
        // The statement still runs: whatever it may rebind or mutate is no longer what we knew.
        // An object it changes, or may keep under another name, is forgotten wherever it is
        // held: inside a call, that includes the caller's copy.
        for name in mutates.iter().chain(reads) {
          self.escape_name(name);
          self.note_mutated(name);
        }
        for name in calls {
          self.call_unseen(name);
        }
        self.escape_operands(operands);
        for name in binds {
          self.bind(name, Ty::External);
        }
        // The function may end in there: what comes after is not on every path.
        if *returns && self.fn_stack.last().is_some_and(|ctx| ctx.func.is_some()) {
          self.record_return(Ty::External);
          if let Some(ctx) = self.fn_stack.last_mut() {
            ctx.left_on_some_path = true;
          }
        }
      }
    }
    Flow::Next
  }

  /// Records that the current path returns `ty`, along with what it required of each parameter.
  fn record_return(&mut self, ty: Ty) {
    self.leave_on_some_path();
    let frame = self.scope.current_frame();
    let Some(ctx) = self.fn_stack.last_mut() else {
      return;
    };
    ctx.ret = Some(match &ctx.ret {
      Some(ret) => ret.join(&ty),
      None => ty,
    });
    let path: Vec<Ty> = ctx
      .params
      .iter()
      .map(|param| frame.param_constraint(param))
      .collect();
    ctx.constraints = Some(match &ctx.constraints {
      Some(constraints) => constraints
        .iter()
        .zip(&path)
        .map(|(a, b)| a.join_constraint(b))
        .collect(),
      None => path,
    });
    // The state this path leaves behind: the function's own variables, for the functions it
    // defined, and everything the path changed outside them.
    let state = self.scope.clone();
    // Paths leave from wherever they are; the frame left behind is read only by closures.
    match &mut ctx.exit_state {
      Some(exit) => exit.merge_as(state, Cause::Elsewhere),
      None => ctx.exit_state = Some(state),
    }
  }

  /// Binds `target` to a value of type `ty`.
  fn assign(&mut self, target: &'m AssignTarget, ty: Ty) {
    // Working out the value raised: nothing is assigned.
    if self.raising.stopped.is_some() || self.raising.caught.is_some() {
      return;
    }
    // Come to by way of something not proven: what is found with it later is not either.
    let ty = match self.relied.on_unseen.get() {
      Some(_) => {
        self.relied.held_unseen.set(true);
        match ty.is_coroutine() {
          true => ty.join(&Ty::External),
          false => ty.declared(),
        }
      }
      None => ty,
    };
    match target {
      AssignTarget::Name(name) => self.bind(name, ty),
      AssignTarget::Attribute { object, attr } => {
        self.note_attribute_assigned(*object, &ty);
        self.assign_attribute(*object, attr, ty);
      }
      AssignTarget::Subscript { object, index } => {
        // `obj.__dict__[name] = value`, the name known: the attribute, put on the object.
        let worked_out = match &self.module.exprs[*object] {
          Expr::Attribute { object: owner, attr } if attr == "__dict__" => {
            self.store_in_instance_dict(*owner, *index, &ty)
          }
          _ => None,
        };
        let index_ty = match worked_out {
          Some((_, true)) => return,
          Some((key, false)) => Some(key),
          None => None,
        };
        let object_ty = self.infer_expr(*object);
        let index_ty = match index_ty {
          Some(key) => key,
          None => self.infer_expr(*index),
        };
        // Nor if working out where to put it did.
        if self.raising.stopped.is_some() || self.raising.caught.is_some() {
          return;
        }
        self.require_dunder(*object, "__setitem__");
        if self.is_sys_modules(*object) {
          self.module_put_in_sys(Some(*index), Some(&index_ty));
        }
        let at = self.module.span(*object).cover(self.module.span(*index));
        self.note_size_change(*object, &object_ty, "__setitem__", std::slice::from_ref(&index_ty), &[*index], at);
        let sliced = matches!(self.module.exprs[*index], Expr::SliceObject { .. });
        if self.refuses_change(&object_ty, "__setitem__", sliced, at) {
          return;
        }
        if !self.usage.item_read && self.takes_what_is_not_there(&object_ty, "__setitem__", std::slice::from_ref(&index_ty), at) {
          return;
        }
        self.check_slice_filled(&object_ty, &index_ty, &ty, at);
        self.assign_item(*object, &object_ty, index_ty, ty);
      }
      AssignTarget::Tuple { names, starred, span } => {
        // Unpacking an object goes through it, which runs its `__iter__` or `__getitem__`.
        if self.load(&ty).instance_class().is_some() {
          self.call_dunder(&ty, "__iter__", Vec::new());
          if self.raising.stopped.is_some() {
            return;
          }
          self.used_unseen(&ty);
        }
        let named = names.len() - usize::from(starred.is_some());
        if self.unpacks_wrong_number(&ty, named, starred.is_some(), *span) {
          // It raised, into a handler here: nothing is assigned.
          if self.raising.stopped.is_some() || self.raising.caught.is_some() {
            return;
          }
          for name in names {
            self.bind(name, Ty::Error);
          }
          return;
        }
        let each = match *starred {
          Some(at) => self.unpacked_around(&ty, names.len(), at),
          None => self.unpacked_to(&ty, names.len()),
        };
        for (name, ty) in names.iter().zip(each) {
          self.bind(name, ty);
        }
      }
    }
  }

  /// Checks that a read of `name` at `id`, if it is a variable of the function being
  /// inferred, finds it assigned: Python raises `UnboundLocalError` otherwise. So does `del`
  /// of it: `verb` is what is done, "read" or "deleted".
  pub(super) fn check_bound(&mut self, name: &str, id: ExprId, verb: &str) {
    let frame = self.scope.current_frame();
    if frame.kind != FrameKind::Function {
      return;
    }
    let through_unfollowed_end = frame.through_unfollowed_end;
    let unbound = match frame.vars.get(name) {
      Some(_) => match frame.unbound.get(name) {
        Some(unbound) => Some(unbound.clone()),
        None => return,
      },
      None => None,
    };
    // Past a read that did not raise, it is bound.
    if unbound.is_some() {
      self.scope.mark_bound(name);
    }
    if self.quiet > 0 || self.budget.exhausted || self.module.has_syntax_errors {
      return;
    }
    let Some(func) = self.fn_stack.last().and_then(|ctx| ctx.func) else {
      return;
    };
    if self
      .def(func)
      .locals
      .binary_search_by(|local| local.as_str().cmp(name))
      .is_err()
    {
      return;
    }
    let span = self.module.span(id);
    // In a call, the path took a branch that ended in a call that is not followed (an
    // `else: parser.error(...)`): that call may not return, and the path not get here.
    if unbound.is_none() && through_unfollowed_end && self.following.depth > 0 {
      self.bind(name, Ty::External);
      return;
    }
    let Some(unbound) = unbound else {
      // No path to here binds it.
      let message = match self.scope.current_frame().deleted.contains(name) {
        true => format!("`{name}` is {verb} after `del` removed it, before anything assigns it again"),
        false => format!("`{name}` is {verb} before anything assigns it"),
      };
      let diagnostic = Diagnostic::new(Rule::Unbound, message, span)
        .with_note("it is a variable of the function, so Python raises `UnboundLocalError`");
      self.report(diagnostic);
      // Reported once: what follows is checked as if it had been assigned.
      self.bind(name, Ty::External);
      return;
    };
    // Some path binds it and another does not. What the definition does whatever its
    // arguments is reported where it is written, not again for each call.
    if self.following.depth > 0 {
      return;
    }
    // A path it is not bound on for no reason but a turn the code may take, or a first time
    // through a loop it is still in: not by leaving part way through a block, nor by a loop
    // that did not go round. A read under a further condition is not taken to be reached on
    // such a path: that condition is often what makes sure the name was bound (`if not
    // forced: answer = ask()` and later `if forced or answer == "yes"`).
    let depth = self.depth();
    let likely = unbound
      .paths
      .iter()
      .filter(|path| !path.elsewhere && path.loops.iter().all(|id| self.loops.active.contains(id)))
      .filter(|path| path.ordinary.is_none_or(|join| depth <= join))
      .min_by_key(|path| !path.loops.is_empty());
    let note = match likely {
      None => return,
      Some(path) if path.loops.is_empty() => {
        "on some path through the function, nothing assigns it before this point"
      }
      Some(_) => "the first time through the loop, nothing assigns it before this point",
    };
    let message = match self.scope.current_frame().deleted.contains(name) {
      true => format!("`{name}` may be {verb} after `del` removed it, before anything assigns it again"),
      false => format!("`{name}` may be {verb} before anything assigns it"),
    };
    let diagnostic = Diagnostic::new(Rule::MaybeUnbound, message, span).with_note(note);
    self.report(diagnostic);
  }

  /// Binds `name` in the current scope. If code we do not evaluate can reach the name at any
  /// time, the value is as good as handed to that code.
  fn bind(&mut self, name: &str, ty: Ty) {
    let ty = match self.scope.volatility(name) {
      None => ty,
      // Code that reads the name may make an object of the class and use it, so its methods
      // may run; that is not the class being changed. (A class it is handed is.)
      Some(false) if matches!(ty, Ty::Class { .. }) => {
        if let Ty::Class { id, .. } = &ty {
          for method in self.methods_of(*id) {
            self.release_function(method);
          }
        }
        ty
      }
      Some(rebound) => {
        self.escape(&ty);
        if rebound { Ty::External } else { ty }
      }
    };
    self.scope.define(name, ty);
  }

  /// The functions `class` defines or inherits, as far as the project's classes go.
  pub(super) fn methods_of(&self, class: usize) -> Vec<usize> {
    let mut methods = self.methods_in_order(class);
    // One function may be several methods (what a decorator wraps each in).
    methods.sort_unstable();
    methods.dedup();
    methods
  }

  /// [`AsDeclared::methods_of`], as the classes list them.
  fn methods_in_order(&self, class: usize) -> Vec<usize> {
    let mut methods = Vec::new();
    for class in &self.classes[class].mro {
      for attr in self.classes[*class].attrs.values() {
        run_through(attr, &mut methods);
      }
      // With what it was given under names not known (see `GIVEN_BY_NAME`).
      if let Some(given) = self.given_by_name(*class) {
        given.functions(&mut methods);
      }
    }
    methods
  }

  /// Calls `method`, a hook Python may call on `object` (`__hash__`, `__eq__`), with nothing
  /// known of its other arguments. Whether it was followed and changed nothing that existed
  /// before it ran (an object, a variable, or an attribute of a class: a hook that counts its
  /// calls on its class has run some number of times not known); otherwise the state is as it
  /// was before.
  fn follow_hook(&mut self, method: usize, object: ObjectRef) -> bool {
    let def = self.def(method);
    let required = def
      .params
      .iter()
      .filter(|param| !param.has_default && param.kind != ParamKind::KeywordOnly)
      .count();
    if def.is_decorated || required == 0 {
      return false;
    }
    let mut args = vec![Ty::Ref(object)];
    args.extend(std::iter::repeat_n(Ty::External, required - 1));
    let before = self.scope.clone();
    let ran_before = self.imports.ran.len();
    let mark = Mark::now();
    let followed = self.call_value(method, args).is_some();
    let unchanged = followed
      && !self.scope.heap.changed_since(&before.heap, mark)
      && self.scope.changed_names(&before).is_empty()
      && !self.scope.class_attrs_changed(&before);
    if !unchanged {
      self.put_back_scope(before, ran_before);
    }
    unchanged
  }

  /// [`TyCheck::used_through`] for the objects inside `ty` but not `ty` itself: what a
  /// container holds, when the container is handed to something that goes through it.
  pub(super) fn contents_used_through(&mut self, ty: &Ty, hooks: &[&str]) {
    if ty.instance_class().is_some() {
      return;
    }
    self.used_through(ty, hooks);
  }

  /// The strings `items` are, one by one, when each is a string written out.
  pub(super) fn strings_written(&self, items: &[ExprId]) -> Option<Ty> {
    let names: Option<Vec<String>> = items
      .iter()
      .map(|item| match &self.module.exprs[*item] {
        Expr::Str(text) => Some(text.clone()),
        _ => None,
      })
      .collect();
    names.map(Ty::exact_strings)
  }

  /// [`TyCheck::hashed`] for each thing `ty` may be.
  pub(super) fn hashed_each(&mut self, ty: &Ty) {
    match ty {
      Ty::Union(members) => {
        for member in members {
          self.hashed(member);
        }
      }
      ty => self.hashed(ty),
    }
  }

  /// A value of type `ty` is hashed: put in a set, or used as a dict key.
  pub(super) fn hashed(&mut self, ty: &Ty) {
    let Some(class) = self.class_of(ty) else {
      return;
    };
    let defines = |hook| self.class_attribute(class, hook).is_some();
    if defines("__hash__") || defines("__eq__") || self.is_opaque(class) {
      self.hashed_through(ty, HASHING);
    }
  }

  /// What `name`, or `name.attr`, holds, read without running code: an attribute the object
  /// holds itself, under a name its class has nothing under, so no descriptor or hook answers.
  fn held_at(&self, path: &[String]) -> Option<Ty> {
    let held = self.scope.lookup(path.first()?)?.clone();
    let Some(attr) = path.get(1) else {
      return Some(held);
    };
    // Of an object that may be any of several, what each holds.
    let objects = match &held {
      Ty::Union(objects) => objects.to_vec(),
      held => vec![held.clone()],
    };
    let mut found = Vec::new();
    for object in &objects {
      let Ty::Instance { class, attrs, .. } = self.load(object) else {
        return None;
      };
      // What the object holds itself comes first, unless the class has a data descriptor
      // under the name (3.3.2.3) or answers every read itself.
      if self
        .class_attribute(class, attr)
        .is_some_and(|found| self.may_be_data_descriptor(found))
        || self.class_attribute(class, "__getattribute__").is_some()
      {
        return None;
      }
      let held = attrs.get(attr)?;
      // Where it is not set, the read raises.
      found.push(held.without_absent().unwrap_or_else(|| held.clone()));
    }
    Some(Ty::union(found))
  }

  /// Whether `found`, what a class holds under a name, may be a data descriptor (one whose class
  /// defines `__set__` or `__delete__`, a property among them), which answers a read through an
  /// object before what the object holds itself (data model 3.3.2.3). A function, a class or a
  /// plain value is not; a value not known may be.
  fn may_be_data_descriptor(&self, found: &Ty) -> bool {
    match found {
      Ty::Union(members) => members.iter().any(|member| self.may_be_data_descriptor(member)),
      Ty::Function { .. }
      | Ty::BoundMethod { .. }
      | Ty::Class { .. }
      | Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Absent
      | Ty::Never
      | Ty::Descriptor(DescriptorKind::Static | DescriptorKind::Class | DescriptorKind::Cached, _) => false,
      Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) => ["__set__", "__delete__"]
        .iter()
        .any(|hook| self.class_attribute(*class, hook).is_some()),
      Ty::Ref(ObjectRef {
        kind: ObjectKind::List | ObjectKind::Set(_) | ObjectKind::Dict | ObjectKind::Plain | ObjectKind::FunctionDict,
        ..
      }) => false,
      _ => true,
    }
  }

  /// What `f(*value)` passes, when it is a tuple, list or `range` of known items, or one of
  /// several of the same length (each item is then any of theirs). Not one an annotation
  /// says is one: which items it has is not known.
  pub(super) fn items_unpacked(&self, value: &Ty) -> Option<Vec<Ty>> {
    let one = |member: &Ty| -> Option<Vec<Ty>> {
      if self.scope.heap.is_declared(member) {
        return None;
      }
      match self.load(member) {
        Ty::Tuple(items) => Some(items),
        Ty::List(_, Some(items)) => Some(items.into_inner()),
        Ty::Range(numbers) => Some(numbers.into_iter().map(|n| Ty::Int(Some(n))).collect()),
        _ => None,
      }
    };
    let each: Vec<Vec<Ty>> = match self.load(value) {
      Ty::Union(members) => members.iter().map(one).collect::<Option<_>>()?,
      _ => vec![one(value)?],
    };
    let length = each.first()?.len();
    if each.iter().any(|items| items.len() != length) {
      return None;
    }
    Some(
      (0..length)
        .map(|index| Ty::union(each.iter().map(|items| items[index].clone())))
        .collect(),
    )
  }

  /// What `f(*value)` passes (6.3.4): its items, where they are known one by one; else, for a
  /// builtin collection or a lazy iterable, whose going through runs no code of the project's,
  /// items of a number not known, each of its element type.
  pub(super) fn unpacked(&self, value: &Ty) -> Option<(Vec<Ty>, Option<Ty>)> {
    if let Some(items) = self.items_unpacked(value) {
      return Some((items, None));
    }
    if self.scope.heap.is_declared(value) {
      return None;
    }
    let each = |member: &Ty| -> Option<Ty> {
      match self.load(member) {
        Ty::List(element, _) | Ty::Set(_, element, _) | Ty::Iterable(element) | Ty::Iterator(element) => Some(*element),
        Ty::Dict { key, .. } => Some(*key),
        Ty::Str(_) | Ty::StrAround(_) => Some(Ty::Str(None)),
        Ty::Tuple(items) => Some(Ty::union(items)),
        Ty::TupleOf(item) => Some(*item),
        Ty::Range(_) => Some(Ty::Int(None)),
        _ => None,
      }
    };
    let element = match self.load(value) {
      Ty::Union(members) => Ty::union(members.iter().map(each).collect::<Option<Vec<_>>>()?),
      _ => each(value)?,
    };
    // Nothing in it: none at all.
    if element == Ty::Never {
      return Some((Vec::new(), None));
    }
    Some((Vec::new(), Some(element)))
  }

  /// What `f(**value)` passes, when it is a dict whose keys are known strings: the keywords
  /// it certainly passes and those it may (see [`Self::keys_of`]).
  #[allow(clippy::type_complexity)]
  pub(super) fn keys_unpacked(&self, value: &Ty) -> Option<(Vec<(String, Ty)>, Vec<(String, Ty)>)> {
    if self.scope.heap.is_declared(value) {
      return None;
    }
    self.keys_of(&self.load(value))
  }

  /// What `f(*name)` passes, `name` holding it: as for any value unpacked (see
  /// [`Self::unpacked`]).
  fn items_held(&self, path: &[String]) -> Option<(Vec<Ty>, Option<Ty>)> {
    let held = self.held_at(path)?;
    self.unpacked(&held)
  }

  /// The keys of the dict `loaded`, each with what any of its values is, when they are all known
  /// strings. A dict whose type says what it may hold does not say which keys it does hold, so each
  /// may be passed or not; one followed key by key says which it certainly holds. Of several, a key each
  /// certainly holds is certainly passed; any other, maybe.
  #[allow(clippy::type_complexity)]
  fn keys_of(&self, loaded: &Ty) -> Option<(Vec<(String, Ty)>, Vec<(String, Ty)>)> {
    if let Ty::Union(members) = loaded {
      let each: Vec<_> = members
        .iter()
        .map(|member| match self.scope.heap.is_declared(member) {
          true => None,
          false => self.keys_of(&self.load(member)),
        })
        .collect::<Option<_>>()?;
      let mut certain: Vec<(String, Ty)> = Vec::new();
      let mut maybe: Vec<(String, Ty)> = Vec::new();
      let add = |into: &mut Vec<(String, Ty)>, name: &str, ty: &Ty| match into
        .iter_mut()
        .find(|(known, _)| known == name)
      {
        Some((_, held)) => *held = held.join(ty),
        None => into.push((name.to_string(), ty.clone())),
      };
      for (name, ty) in each.iter().flat_map(|(certain, _)| certain) {
        let everywhere = each
          .iter()
          .all(|(certain, _)| certain.iter().any(|(other, _)| other == name));
        if everywhere {
          add(&mut certain, name, ty);
        } else {
          add(&mut maybe, name, ty);
        }
      }
      for (name, ty) in each.iter().flat_map(|(_, maybe)| maybe) {
        add(&mut maybe, name, ty);
      }
      maybe.retain(|(name, _)| !certain.iter().any(|(known, _)| known == name));
      return Some((certain, maybe));
    }
    // Each key with what it holds: one certainly there is passed, and one that may not be
    // is passed or not.
    if let Some(entries) = loaded.entries().filter(|entries| Ty::all_named(entries)) {
      let mut certain = Vec::new();
      let mut maybe = Vec::new();
      for (name, entry) in entries {
        let name = name.name().unwrap_or_default().to_string();
        let passed = (name, entry.value.clone());
        match entry.present {
          true => certain.push(passed),
          false => maybe.push(passed),
        }
      }
      return Some((certain, maybe));
    }
    let Ty::Dict { key, value, .. } = loaded else {
      return None;
    };
    let value = value.read_element();
    let Some(keys) = key.key_strings() else {
      // Keys not known, which are names where the call goes on: each keyword may be passed,
      // with any of the values. Which is not known, so neither is what a parameter gets.
      return Some((
        Vec::new(),
        vec![(call::ANY_KEYWORD.to_string(), Ty::External)],
      ));
    };
    let maybe = keys.into_iter().map(|key| (key, value.clone())).collect();
    Some((Vec::new(), maybe))
  }

  /// The definition of function `id`.
  fn def(&self, id: usize) -> &'m FunctionDef {
    self.functions[id].def
  }

  /// Forgets the objects that a join of two paths stopped naming.
  fn settle(&mut self) {
    for value in self.scope.take_lost() {
      self.forget_held(&value);
    }
  }

  /// The body uses `expr` with syntax that method `dunder` of its class answers (`expr[i]`,
  /// `expr + 1`, `len(expr)`). If it is a parameter, that is something the argument must define.
  pub(super) fn require_dunder(&mut self, expr: ExprId, dunder: &str) {
    if let Expr::Name(name) = &self.module.exprs[expr] {
      if self.scope.constrain_param(name, dunder).is_some_and(|(_, required)| required) {
        self.note_use(expr, uses::Need::Method(dunder.into()));
      }
      // `None` defines none of these: had it been `None`, this path would have ended here.
      self.narrow_none(name, false);
    }
  }

  /// Whether a value of type `actual` defines operator method `dunder`, when that is certain
  /// either way. These are looked up on the class, never on the object, and every object has
  /// the ordering methods without supporting ordering, so this is not an attribute lookup.
  pub(super) fn defines_operator(&self, actual: &Ty, dunder: &str) -> Option<bool> {
    match actual {
      Ty::None | Ty::Function { .. } | Ty::BoundMethod { .. } => Some(false),
      Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(_),
        ..
      }) => {
        let class = self.class_of(actual)?;
        if self.class_attribute(class, dunder).is_some() {
          Some(true)
        } else if self.is_opaque(class) {
          None
        } else {
          Some(false)
        }
      }
      // A number is neither subscriptable nor sized.
      Ty::Int(_) | Ty::Float(_) | Ty::Bool(_)
        if dunder.ends_with("item__") || dunder == "__len__" =>
      {
        Some(false)
      }
      // A value only declared to be one may be of a subclass: what is said of it rests on the
      // declaration (`load` notes that).
      Ty::Declared(inner) => {
        self.load(actual);
        self.defines_operator(inner, dunder)
      }
      Ty::Ref(ObjectRef {
        kind: kind @ (ObjectKind::List | ObjectKind::Set(_) | ObjectKind::Dict),
        ..
      }) => {
        self.load(actual);
        let lacks = match kind {
          ObjectKind::List => LIST_LACKS,
          ObjectKind::Set(_) => SET_LACKS,
          _ => DICT_LACKS,
        };
        lacks.contains(&dunder).then_some(false)
      }
      Ty::Str(_) | Ty::StrAround(_) | Ty::Tuple(_) | Ty::TupleOf(_) => SEQUENCE_LACKS.contains(&dunder).then_some(false),
      _ => None,
    }
  }

  /// Puts a new object holding `contents` in the store; the value is the reference to it.
  pub(super) fn alloc(&mut self, contents: Ty) -> Ty {
    self.scope.heap.alloc(contents)
  }

  /// `ty` itself, unless it is a reference to an object: then what the object holds.
  pub(super) fn load(&self, ty: &Ty) -> Ty {
    if self.scope.heap.is_declared(ty) {
      self.relied.on_declared.set(true);
    }
    self.scope.heap.load(ty)
  }

  /// What iterating over a value of type `ty` gives.
  pub(super) fn elements_of(&self, ty: &Ty) -> Ty {
    match ty {
      Ty::Union(members) => Ty::union(
        self
          .holding_something(members)
          .into_iter()
          .map(|member| self.elements_of(member)),
      ),
      ty => match self.load(ty) {
        Ty::StubInstance(stub, arguments) => {
          self.stub_elements(&stub, &arguments, 0).declared_deep()
        }
        loaded => loaded.iter_element(),
      },
    }
  }

  /// `ty` as it is shown: with what its objects hold in place of the references to them.
  pub(super) fn show(&self, ty: &Ty) -> Ty {
    self.scope.heap.detach(ty)
  }

  /// The type of a value that is `a` on one path and `b` on another.
  pub(super) fn join(&mut self, a: &Ty, b: &Ty) -> Ty {
    let mut joined = a.join(b);
    self.scope.heap.compact(&mut joined);
    joined
  }

  /// `@dataclass` on class `id`, whose body has just run, if a decorator is
  /// `dataclasses.dataclass`: the `__init__` it makes is defined in the body, as the class
  /// defines no `__init__` of its own. Not where a base the class inherits from is a dataclass
  /// too, or is not known and may be: its fields come first, and are not written out here.
  fn make_dataclass(&mut self, id: usize, def: &'m hir::ClassDef) {
    let Some(dataclass) = &def.dataclass else {
      return;
    };
    if !self.decorated_as_dataclass(&def.decorators) {
      return;
    }
    // What the class holds under a field declared with `field(...)`: its default, or nothing.
    for (name, value) in &dataclass.class_values {
      match value {
        Some(value) => {
          let value = self.infer_expr(*value);
          self.bind(name, value);
        }
        None => self.scope.unbind(name),
      }
    }
    // One built on another has that one's fields first; one on what is not known may.
    if let Some(names) = &dataclass.match_args {
      let alone = self.classes[id].mro[1..].iter().all(|base| {
        let base = &self.classes[*base];
        !base.dataclass && (!base.outside || base.library_bases.is_some())
      });
      let names = names.iter().map(|name| Ty::Str(Some(name.as_str().into()))).collect();
      self.bind("__match_args__", if alone { Ty::Tuple(names) } else { Ty::External });
    }
    match &dataclass.init {
      Some(init)
        if !self.classes[id].mro.iter().any(|base| self.classes[*base].outside && self.classes[*base].library_bases.is_none())
          && !self.classes[id].mro[1..].iter().any(|base| self.classes[*base].dataclass)
          && !self.scope.current_frame().vars.contains_key("__init__") =>
      {
        let defaults = self.evaluate_defaults(&init.params);
        let ty = self.infer_function_def(init);
        self.keep_defaults(&ty, defaults);
        self.bind("__init__", ty);
        self.classes[id].dataclass = true;
      }
      // Its own `__init__`, or one it inherits.
      None => self.classes[id].dataclass = true,
      Some(_) => {}
    }
  }

  /// Whether one of these decorators, each a call on the class, is `dataclasses.dataclass`, or
  /// what calling it makes (`@dataclass(frozen=True)`), read without running anything.
  fn decorated_as_dataclass(&self, decorators: &[ExprId]) -> bool {
    decorators.iter().any(|call| {
      let Expr::Call { callee, .. } = &self.module.exprs[*call] else {
        return false;
      };
      let callee = match &self.module.exprs[*callee] {
        Expr::Call { callee: maker, .. } => *maker,
        _ => *callee,
      };
      matches!(self.peek_class(callee), Some(Ty::Stub(stub)) if &*stub.name == "dataclasses.dataclass")
    })
  }

  /// Evaluates the decorators of a definition, each lowered as a call on the name defined, before
  /// anything else of it (8.7, 8.8): the name holds what it did before. What an attribute is
  /// looked up on (`registry` in `@registry.add`) is evaluated here, and the attribute where the
  /// decorator is applied, which is where a call finds its method.
  fn evaluate_decorators(&mut self, calls: &'m [ExprId]) -> Vec<(ExprId, Option<Given>)> {
    let module = self.module;
    let mut evaluated = Vec::new();
    for call in calls {
      let Expr::Call { callee, .. } = &module.exprs[*call] else {
        continue;
      };
      let expr = match &module.exprs[*callee] {
        Expr::Attribute { object, .. } => *object,
        // A builtin, which is what it is whenever it is read, and is called by its name.
        Expr::Name(name)
          if self.scope.lookup(name).is_none()
            && !module.bound_names.contains(name)
            && !module.rebound_names.contains(name) =>
        {
          evaluated.push((*call, None));
          continue;
        }
        _ => *callee,
      };
      let (ty, relied) = self.relying_apart(|this| this.infer_expr(expr));
      evaluated.push((*call, Some(self.given_here(expr, ty, relied))));
    }
    evaluated
  }

  fn given_here(&self, expr: ExprId, ty: Ty, relied: bool) -> Given {
    Given {
      module: self.current,
      activation: self.scope.current_frame().activation,
      expr,
      ty,
      relied,
    }
  }

  /// What `expr` has given already in the definition being run, if it is part of one.
  fn given(&self, expr: ExprId) -> Option<&Given> {
    self.given.iter().rev().find(|given| {
      given.expr == expr
        && given.module == self.current
        && given.activation == self.scope.current_frame().activation
    })
  }

  /// Binds `name` to what `decorators`, as [`TyCheck::evaluate_decorators`] gave them, make of
  /// `made`, the function or class just defined. The one nearest the definition is applied
  /// first, each to what the one before gave, and the name is bound once they all have been.
  /// `previous` is what the name held before the definition, for `@name.setter`.
  fn bind_decorated(
    &mut self,
    name: &str,
    made: Ty,
    decorators: Vec<(ExprId, Option<Given>)>,
    previous: Option<Ty>,
  ) {
    let mut value = made;
    for (call, evaluated) in decorators.into_iter().rev() {
      if let Some(property) = self.extends_property(name, call, previous.as_ref(), &value) {
        value = property;
        continue;
      }
      let Expr::Call { args, .. } = &self.module.exprs[call] else {
        continue;
      };
      let before = self.given.len();
      let defined = self.given_here(args[0], value, false);
      self.given.push(defined);
      self.given.extend(evaluated);
      value = self.infer_expr(call);
      self.given.truncate(before);
      // It raised: the name is not bound.
      if self.raising.stopped.is_some() {
        return;
      }
    }
    self.bind(name, value);
  }

  /// `object.attr = value`, where the object's class holds a property with a setter of the
  /// project's under `attr` and reads and writes attributes as Python's rules say: the setter is
  /// called with the object and the value, and followed. Whether it was.
  fn follow_property_setter(&mut self, object_ty: &Ty, attr: &str, value: &Ty) -> bool {
    self.follow_property_setter_as(object_ty, attr, value, false)
  }

  /// [`TyCheck::follow_property_setter`]; `past_setattr` as for
  /// [`TyCheck::follow_write_hook_as`].
  fn follow_property_setter_as(&mut self, object_ty: &Ty, attr: &str, value: &Ty, past_setattr: bool) -> bool {
    let Some(class) = object_ty.instance_class() else {
      return false;
    };
    if is_dunder(attr) || (self.classes[class].writes_hooked && !past_setattr) || !self.reads_plainly(class) {
      return false;
    }
    let Some(Ty::Descriptor(DescriptorKind::Property(Accessor::Function(setter), _), _)) =
      self.class_attribute(class, attr).cloned()
    else {
      return false;
    };
    if let Some(returned) = self.call_value(setter, vec![object_ty.clone(), value.clone()]) {
      self.stop_unless_returned(&returned);
      return true;
    }
    self.run_unseen(setter);
    false
  }

  /// `@name.setter`, `@name.deleter` or `@name.getter` on a definition of `name`, where
  /// `name` was a property: the property it gives. The function added runs where the attribute
  /// is assigned or deleted on an object of the class, which is followed where the object is
  /// known, or by code not followed that has one, which releases the class's methods, these
  /// among them (see `AsDeclared::methods_of`).
  fn extends_property(&mut self, name: &str, call: ExprId, previous: Option<&Ty>, added: &Ty) -> Option<Ty> {
    let Some(Ty::Descriptor(DescriptorKind::Property(setter, deleter), getter)) = previous else {
      return None;
    };
    let Expr::Call { callee, .. } = &self.module.exprs[call] else {
      return None;
    };
    let Expr::Attribute { object, attr } = &self.module.exprs[*callee] else {
      return None;
    };
    if !matches!(&self.module.exprs[*object], Expr::Name(on) if on == name) {
      return None;
    }
    let added = Some(added.clone());
    let accessor = |function: &Ty| match function {
      Ty::Function { id, .. } => Accessor::Function(*id),
      Ty::None => Accessor::Missing,
      _ => Accessor::Unseen,
    };
    match (attr.as_str(), added) {
      ("getter", Some(function @ Ty::Function { .. })) => Some(Ty::Descriptor(
        DescriptorKind::Property(*setter, *deleter),
        Box::new(function),
      )),
      ("setter", Some(function)) => {
        if accessor(&function) == Accessor::Unseen {
          self.escape(&function);
        }
        Some(Ty::Descriptor(DescriptorKind::Property(accessor(&function), *deleter), getter.clone()))
      }
      ("deleter", Some(function)) => {
        if accessor(&function) == Accessor::Unseen {
          self.escape(&function);
        }
        Some(Ty::Descriptor(DescriptorKind::Property(*setter, accessor(&function)), getter.clone()))
      }
      _ => None,
    }
  }

  /// `expr` is put somewhere it can be reached under another name (assigned, stored in a
  /// collection). If it is a parameter of the function being inferred, attributes may then be
  /// set on it without the checker seeing which parameter they land on.
  pub(super) fn note_alias(&mut self, expr: ExprId) {
    if let Expr::Name(name) = &self.module.exprs[expr] {
      self.note_mutated(name);
    }
  }

  /// Records that the function being inferred may set attributes on its parameter `name`.
  pub(super) fn note_mutated(&mut self, name: &str) {
    let param = self
      .scope
      .alias_of(name)
      .unwrap_or_else(|| name.to_string());
    if self.scope.taint(&param)
      && let Some(ctx) = self.fn_stack.last_mut()
    {
      ctx.mutated.insert(param);
    }
  }

  /// Calls the method `dunder` that the language calls implicitly on `object` (`__len__` for
  /// `len(object)`, `__bool__` for `if object:`), if its class defines one. `None` if `object`
  /// is not an instance or its class has no such method, in which case nothing runs.
  pub(super) fn call_dunder(&mut self, object: &Ty, dunder: &str, args: Vec<Ty>) -> Option<Ty> {
    let class = self.class_of(object)?;
    let mut all = vec![object.clone()];
    all.extend(args);
    match self.class_attribute(class, dunder)? {
      // A declared object may be of a subclass, whose method is another: this one may run.
      Ty::Function { id, .. } if self.scope.heap.is_of_declared_class(object) => {
        let id = *id;
        self.run_unseen(id);
        for value in &all[1..] {
          self.escape(value);
        }
        let awaited = std::mem::take(&mut self.usage.awaiting_value);
        Some(self.unseen_return(id, awaited))
      }
      Ty::Function { id, .. } => {
        let id = *id;
        let awaited = self.usage.awaiting_value;
        let returned = self.call_value(id, all.clone()).unwrap_or_else(|| {
          // It ran, or will, without being followed.
          self.run_unseen(id);
          for value in &all {
            self.escape(value);
          }
          self.unseen_return(id, awaited)
        });
        // `__next__` raises where there is no more: whatever asked it goes on (3.3.7).
        if dunder != "__next__" {
          self.stop_unless_returned(&returned);
        }
        Some(returned)
      }
      // Something other than a plain method under that name.
      _ => {
        for value in &all {
          self.escape(value);
        }
        Some(Ty::External)
      }
    }
  }

  /// Whether a value of this type is truthy, when that is known. For an instance this is what
  /// its `__bool__` or `__len__` says, which is called to find out.
  pub(super) fn truthiness_of(&mut self, ty: &Ty) -> Option<bool> {
    // An object that is a dict, with no `__bool__` of its own: as the dict it holds.
    if let Some(held) = self.held_dict_for(ty, "__len__")
      && self.class_of(ty).is_some_and(|class| self.class_attribute(class, "__bool__").is_none())
    {
      return self.truthiness_of(&held);
    }
    // What a declared value is like is taken on trust; which way a test of it goes is not
    // something to build on, since everything on the path taken would rest on it.
    if self.scope.heap.is_declared(ty) {
      return None;
    }
    // A class is truthy unless its metaclass says otherwise.
    if let Ty::Class { id, .. } = ty
      && (self.classes[*id].outside || self.metaclass_hooks(*id))
    {
      return None;
    }
    if self.class_of(ty).is_none() {
      return match ty {
        // A list, set or dict is truthy when it holds anything: certainly, when an item or
        // key is known to be there. An object nothing is known about may define `__bool__`.
        Ty::Ref(_) => match self.load(ty) {
          Ty::Dict {
            entries: Some(entries),
            ..
          }
          | Ty::Set(_, _, Some(entries))
            if entries.values().any(|entry| entry.present) && !self.stands_for_several(ty) => {
            Some(true)
          }
          _ => self.known_len(ty).map(|length| length != 0),
        },
        ty => ty.truthiness(),
      };
    }
    if let Some(result) = self.call_dunder(ty, "__bool__", Vec::new()) {
      return match result {
        Ty::Bool(known) => known,
        _ => None,
      };
    }
    match self.call_dunder(ty, "__len__", Vec::new()) {
      Some(Ty::Int(Some(length))) => Some(length != 0),
      Some(_) => None,
      None => {
        let class = self.exact_instance(ty)?;
        self.objects_are_true(class).then_some(true)
      }
    }
  }

  /// Whether the objects of `class` are true whatever they hold: it certainly defines neither
  /// `__bool__` nor `__len__` (Library Reference, "Truth Value Testing").
  fn objects_are_true(&self, class: usize) -> bool {
    !self.bases_hidden(class)
      && !self.classes[class].outside
      && ["__bool__", "__len__"].iter().all(|name| self.class_attribute(class, name).is_none())
  }

  /// How many items `ty` holds, when the source fixes that: a tuple; a string written out; a
  /// list whose items are known; a dict whose keys are all certainly there, or a view of one;
  /// any of these known to be empty. Not an object that stands for several, nor one whose
  /// contents are taken on trust.
  pub(super) fn known_len(&self, ty: &Ty) -> Option<usize> {
    if let Some(held) = self.held_dict_for(ty, "__len__") {
      return self.known_len(&held);
    }
    if self.scope.heap.is_declared(ty) || self.stands_for_several(ty) {
      return None;
    }
    // A view is not loaded: it is the dict it shows that holds the items. An iterator has no
    // length.
    if let Ty::View(dict, part) = ty {
      return part.of_dict().then(|| self.known_len(dict)).flatten();
    }
    match self.load(ty) {
      Ty::Tuple(items) => Some(items.len()),
      Ty::Range(numbers) => Some(numbers.len()),
      Ty::Str(Some(text)) => Some(text.chars().count()),
      Ty::List(_, Some(items)) => Some(items.len()),
      Ty::List(elements, _) | Ty::Set(_, elements, _) if *elements == Ty::Never => Some(0),
      Ty::Set(_, _, Some(members))
        if members.values().all(|member| member.present) && Ty::distinct_keys(&members) =>
      {
        Some(members.len())
      }
      Ty::Dict { key, .. } if *key == Ty::Never => Some(0),
      Ty::Dict {
        entries: Some(entries),
        ..
      } if entries.values().all(|entry| entry.present) && Ty::distinct_keys(&entries) => {
        Some(entries.len())
      }
      _ => None,
    }
  }

  /// Whether `ty` is an object of the store that stands for several (see
  /// [`crate::heap::Heap::is_summary`]): what one of them holds is not known exactly.
  pub(super) fn stands_for_several(&self, ty: &Ty) -> bool {
    matches!(ty, Ty::Ref(object) if self.scope.heap.is_summary(*object))
  }

  /// `lhs op rhs` through an operator method, if either operand is an instance whose class
  /// defines one.
  pub(super) fn binary_dunder(&mut self, op: BinaryOp, lhs: &Ty, rhs: &Ty) -> Option<Ty> {
    let (method, reflected) = ops::binary_methods(op);
    // A string formats the values itself: `__rmod__` is asked only of a string's subclass.
    if op == BinaryOp::Mod
      && matches!(self.load(lhs), Ty::Str(_) | Ty::StrAround(_))
      && self.formats_as_str(&self.load(rhs))
    {
      return None;
    }
    if self.reflected_first(lhs, rhs, reflected) {
      return self.call_dunder(rhs, reflected, vec![lhs.clone()]);
    }
    self
      .call_dunder(lhs, method, vec![rhs.clone()])
      .or_else(|| self.call_dunder(rhs, reflected, vec![lhs.clone()]))
  }

  /// Whether Python asks `rhs` first, through its method `reflected`: it does when `rhs` is
  /// of a subclass of `lhs`'s class that has its own answer.
  fn reflected_first(&self, lhs: &Ty, rhs: &Ty, reflected: &str) -> bool {
    let (Some(left), Some(right)) = (self.class_of(lhs), self.class_of(rhs)) else {
      return false;
    };
    left != right
      && self.is_subclass(right, left) == Some(true)
      && match self.class_attribute(right, reflected) {
        Some(own) => self.class_attribute(left, reflected) != Some(own),
        None => false,
      }
  }

  /// `lhs op rhs` through a comparison method, if either operand is an instance whose class
  /// defines one.
  fn compare_dunder(&mut self, op: CompareOp, lhs: &Ty, rhs: &Ty) -> Option<Ty> {
    let (method, reflected) = match op {
      CompareOp::Eq => ("__eq__", "__eq__"),
      CompareOp::NotEq => ("__ne__", "__ne__"),
      CompareOp::Is | CompareOp::IsNot => return None,
      ordering => ops::ordering_methods(ordering)?,
    };
    let direct = if self.reflected_first(lhs, rhs, reflected) {
      self.call_dunder(rhs, reflected, vec![lhs.clone()])
    } else {
      let direct = self.call_dunder(lhs, method, vec![rhs.clone()]);
      direct.or_else(|| self.call_dunder(rhs, reflected, vec![lhs.clone()]))
    };
    // `!=` falls back on `__eq__`.
    match (direct, op) {
      (None, CompareOp::NotEq) => {
        let equal = if self.reflected_first(lhs, rhs, "__eq__") {
          self.call_dunder(rhs, "__eq__", vec![lhs.clone()])
        } else {
          let equal = self.call_dunder(lhs, "__eq__", vec![rhs.clone()]);
          equal.or_else(|| self.call_dunder(rhs, "__eq__", vec![lhs.clone()]))
        }?;
        Some(match equal {
          Ty::Bool(known) => Ty::Bool(known.map(|equal| !equal)),
          _ => Ty::External,
        })
      }
      (result, _) => result,
    }
  }

  /// Whether `==` on a value of this type may be answered by an `__eq__` we do not follow.
  pub(super) fn eq_is_hooked(&self, ty: &Ty) -> bool {
    match ty {
      Ty::Ref(object) if matches!(object.kind, ObjectKind::Instance(_)) => {
        match self.class_of(ty) {
          Some(class) => {
            self.is_opaque(class)
              || self.class_attribute(class, "__eq__").is_some()
              || self.class_attribute(class, "__ne__").is_some()
          }
          // Nothing is known about the object, its class included.
          None => true,
        }
      }
      // A metaclass may define how the class itself compares.
      Ty::Class { id, .. } => self.classes[*id].outside || self.metaclass_hooks(*id),
      Ty::Union(members) => members.iter().any(|member| self.eq_is_hooked(member)),
      _ => false,
    }
  }

  /// What expression `id` evaluates to. Where working it out raises, on every path from the
  /// start of the statement, the rest of the statement does not run: nothing after it is
  /// evaluated, and the statement ends there (see [`TyCheck::infer_stmt`]).
  fn infer_expr(&mut self, id: ExprId) -> Ty {
    if self.raising.stopped.is_some() {
      return Ty::Never;
    }
    if !self.given.is_empty()
      && let Some(given) = self.given(id)
    {
      if given.relied {
        self.relied.on_declared.set(true);
      }
      return given.ty.clone();
    }
    // What this expression is worked out from. If any of it was taken on trust from an
    // annotation, so is the result.
    let outside = self.relied.on_declared.replace(false);
    let site = crate::heap::note_site(self.current, self.module.span(id));
    let made_at = crate::heap::enter_expression((self.current, u32::from(id.into_raw())));
    let ty = self.infer_expression(id);
    crate::heap::leave_expression(made_at);
    crate::heap::restore_site(site);
    let relied = self.relied.on_declared.get();
    self.relied.on_declared.set(outside || relied);
    let mut ty = if relied { ty.declared() } else { ty };
    if self.asked_before(id, &ty) {
      ty = Ty::External;
    }
    if ty == Ty::None && self.usage.refusing_none.is_some() {
      self.note_refused_none(id);
    }
    // A variable may hold what no path gives it (the element of a loop over nothing); anything
    // else with no value is code that ran and never gave one.
    if ty == Ty::Never && !matches!(self.module.exprs[id], Expr::Name(_)) {
      self.stop_here();
    }
    if self.raising.watched > 0 && self.not_known(&ty) {
      self.may_raise_anything();
    }
    if crate::heap::explaining() {
      self.why.values.insert((self.current, id), ty.clone());
    }
    ty
  }

  /// Something the statement being inferred evaluates, or runs by itself (a special method),
  /// raised: the statement ends here, if this is on every path from its start. On some paths
  /// only, it goes on from the others.
  pub(super) fn stop_here(&mut self) {
    if self.raising.stopped.is_none()
      && self.raising.statement_began == Some((self.depth(), self.scope.current_frame().activation))
    {
      self.raising.stopped = Some(Box::new(self.scope.clone()));
      self.raising.stopped_held = crate::heap::stores_held();
    }
  }

  /// Runs `work` for one of several things the statement may do here, from a state of its own
  /// that is joined with the others': what raises in it does not end the statement.
  pub(super) fn as_one_of_several<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
    let began = self.raising.statement_began.take();
    let result = work(self);
    self.raising.statement_began = began;
    result
  }

  /// [`TyCheck::stop_here`], if `returned` says that what ran never returned.
  pub(super) fn stop_unless_returned(&mut self, returned: &Ty) {
    if *returned == Ty::Never {
      self.stop_here();
    }
  }

  /// Whether `ty` is, or may be, a value whose methods are not followed: one not known, one a
  /// declaration says is of some class, or an object of the standard library. Using it may run
  /// any code (see [`Raises`]).
  fn not_known(&self, ty: &Ty) -> bool {
    match ty {
      Ty::External | Ty::Declared(_) | Ty::StubInstance(..) => true,
      Ty::Ref(target) => self.scope.heap.is_declared(ty) || self.scope.heap.is_summary(*target),
      Ty::Union(members) => members.iter().any(|member| self.not_known(member)),
      _ => false,
    }
  }

  /// Code not followed may have run, or a value not known been had: what is being gone
  /// through may have raised anything (see [`Raises`]).
  pub(super) fn may_raise_anything(&mut self) {
    if self.raising.watched > 0 {
      self.raising.seen.anything += 1;
    }
  }

  /// A module may not have been found, or not bound a name imported from it: what is being
  /// gone through may have raised `ImportError` (see [`Raises`]).
  pub(super) fn may_raise_import(&mut self) {
    if self.raising.watched > 0 {
      self.raising.seen.import += 1;
    }
  }

  fn infer_expression(&mut self, id: ExprId) -> Ty {
    let module = self.module;
    let ty = match &module.exprs[id] {
      Expr::Int(value) => Ty::Int(Some(*value)),
      Expr::Float(value) => Ty::Float(Some(*value)),
      Expr::Str(value) => Ty::Str(Some(value.clone().into())),
      // Certainly a `bytes`, whose methods are what its stub declares.
      Expr::Bytes => match self.stdlib.class_named("builtins", "bytes") {
        Some(class) => match self.stdlib.value(class) {
          Ty::Stub(stub) => Ty::StubInstance(stub, Vec::new()),
          _ => Ty::External,
        },
        None => Ty::External,
      },
      Expr::Bool(value) => Ty::Bool(Some(*value)),
      Expr::None => Ty::None,
      Expr::Name(name)
        if !self.held_generators.is_empty()
          && self.held_generators.contains_key(&(
            self.current,
            self.scope.current_frame().activation,
            module.span(id),
          )) =>
        self.held_generator_run(name, id),
      Expr::Name(name) => self.infer_name(name, id),
      Expr::Attribute { object, attr } => {
        let object_ty = self.infer_expr(*object);
        self.infer_attribute(id, *object, &object_ty, attr)
      }
      Expr::Call {
        callee,
        args,
        keywords,
      } => self.infer_written_call(id, *callee, args, keywords),
      // Laid out, as any is that was not lowered as a fallback (see `hir::Spread`).
      Expr::UnpackingCall {
        callee,
        values,
        spread,
        forwarded: false,
      } if !spread.rest.is_empty() || !spread.mappings.is_empty() => self.infer_spread_call(id, *callee, values, spread),
      Expr::UnpackingCall {
        callee,
        values,
        spread,
        forwarded,
      } => self.infer_unpacking_call(*callee, values, forwarded.then_some((id, spread))),
      Expr::ForwardingCall {
        call,
        star,
        double_star,
        sequence,
        mapping,
        fallback,
      } => self.infer_forwarding_call(*call, *star, *double_star, sequence.as_deref(), mapping.as_deref(), *fallback),
      Expr::List(items) => self.infer_list(items),
      Expr::Set(items) => self.infer_set(items),
      Expr::Tuple(items) => {
        for item in items {
          self.note_alias(*item);
        }
        Ty::Tuple(items.iter().map(|item| self.infer_expr(*item)).collect())
      }
      Expr::UnpackingDisplay { kind, items } => self.infer_unpacking_display(*kind, items),
      Expr::UnpackingDict(items) => self.infer_unpacking_dict(items),
      Expr::Dict(items) => self.infer_dict(items),
      Expr::Subscript { object, index } => self.infer_subscription(id, *object, *index),
      Expr::Slice {
        object,
        start,
        stop,
        step,
      } => self.infer_slice(id, *object, [*start, *stop, *step]),
      Expr::SliceObject { start, stop, step } => self.infer_slice_object([*start, *stop, *step]),
      Expr::Binary { op, lhs, rhs } => self.infer_binary_operation(id, *op, *lhs, *rhs),
      Expr::Unary { op, operand } => self.infer_unary_operation(id, *op, *operand),
      Expr::Compare { op, lhs, rhs } => self.infer_comparison(*op, *lhs, *rhs),
      Expr::Membership {
        negated,
        element,
        container,
      } => self.infer_membership(*negated, *element, *container),
      Expr::BoolOp { op, lhs, rhs } => self.infer_bool_op(id, *op, *lhs, *rhs),
      Expr::IfExp { test, body, orelse } => self.infer_conditional(*test, *body, *orelse),
      Expr::Suspend(hir::SuspendKind::Await, Some(value))
        if matches!(
          &module.exprs[*value],
          Expr::Call { .. } | Expr::ForwardingCall { .. } | Expr::UnpackingCall { .. }
        ) =>
        self.infer_awaited_call(*value),
      Expr::Suspend(hir::SuspendKind::Await, Some(value)) => {
        let ty = self.infer_expr(*value);
        self.await_value(*value, ty, false)
      }
      Expr::Suspend(kind, value) => self.infer_suspend(*kind, *value),
      Expr::Lambda(def) => {
        // As for a `def`: the function keeps what its defaults give.
        let defaults = self.evaluate_defaults(&def.params);
        let function = self.infer_function_def(def);
        self.keep_defaults(&function, defaults);
        function
      }
      Expr::Comprehension(comprehension) => self.infer_comprehension_here(id, comprehension),
      Expr::Named { target, value } => {
        let ty = self.infer_expr(*value);
        self.bind(target, ty.clone());
        ty
      }
      Expr::HasShape { subject, shape } => self.infer_has_shape(id, *subject, *shape),
      Expr::MatchArg { class, index, given } => self.infer_match_arg(id, *class, *index, *given),
      Expr::FString(pieces) => self.infer_fstring(id, pieces),
      Expr::Opaque { parts, gives_str } => {
        let tys: Vec<Ty> = parts.iter().map(|part| self.infer_expr(*part)).collect();
        // The operation may call methods of the objects it is given (`__mod__`,
        // `__contains__`, `__format__`).
        for ty in &tys {
          self.used_unseen(ty);
        }
        if *gives_str {
          Ty::Str(None)
        } else {
          Ty::External
        }
      }
      Expr::Unsupported {
        binds,
        reads,
        calls,
        operands,
      } => {
        for name in reads {
          self.escape_name(name);
        }
        for name in calls {
          self.call_unseen(name);
        }
        self.escape_operands(operands);
        for name in binds {
          self.bind(name, Ty::External);
        }
        Ty::External
      }
    };
    // Too large to keep working with: nothing is claimed about it.
    if ty.exceeds(MAX_TYPE_SIZE) {
      Ty::External
    } else {
      ty
    }
  }

  /// Records that what is being inferred depends on `classes` staying as they are.
  pub(super) fn note_consulted(&self, classes: &[usize]) {
    self.consulted.borrow_mut().extend(classes);
  }

  /// The objects the current module's [`Names::unchanged`] hold, where they hold
  /// only values: a function body sees them as they are, since nothing can have changed them by
  /// the time it runs.
  pub(super) fn unchanged_here(&self) -> Vec<crate::ty::ObjId> {
    let mut kept = Vec::new();
    for name in &self.names.unchanged[self.current] {
      if self.names.star_shadowed[self.current].contains(name) {
        continue;
      }
      if let Some(Ty::Ref(object)) = self.scope.module_variable(self.current, name)
        && !self.scope.heap.is_summary(*object)
        && !self.scope.heap.hides_values(*object)
      {
        let known = self.names.only_values.borrow().get(&object.id).copied();
        let found = known.unwrap_or_else(|| {
          let found = self.only_values(*object);
          self.names.only_values.borrow_mut().insert(object.id, found);
          found
        });
        match found {
          state::OnlyValues::No => {}
          state::OnlyValues::Yes => kept.push(object.id),
          state::OnlyValues::OfClass(class, held) => {
            if self.classes[class].patches == 0
              && !self.scope.heap.is_summary(held)
              && !self.scope.heap.hides_values(held)
            {
              kept.extend([object.id, held.id]);
            }
          }
        }
      }
    }
    kept
  }

  /// Whether `object` holds only values, or is a dict of them of a class built on `dict`.
  fn only_values(&self, object: ObjectRef) -> state::OnlyValues {
    let contents = self.scope.heap.contents(object);
    match &contents {
      Ty::Instance { class, attrs, .. } => match attrs.get(HELD_DICT) {
        Some(Ty::Ref(held))
          if self.classes[*class].holds_dict
            && attrs.len() == 1
            && !self.scope.heap.contents(*held).holds_objects() =>
        {
          state::OnlyValues::OfClass(*class, *held)
        }
        _ => state::OnlyValues::No,
      },
      _ if contents.holds_objects() => state::OnlyValues::No,
      _ => state::OnlyValues::Yes,
    }
  }

  /// Naming and binding (4.2.2): a body looks a global name up when it runs, and before the
  /// module binds it the lookup raises `NameError`. A table the module binds once, after this
  /// definition, to a display of literals, which nothing binds again, sets from outside or
  /// changes, is then that display whenever the body reads it, whatever ran in between: the body
  /// is checked with it bound so.
  fn bind_tables_bound_later(&mut self) {
    // Given names by a name not known, in code followed (`setattr(module, name, value)` on a
    // module handed to a function): any of them may be another value.
    if self.given_unseen.modules.contains(&self.current) {
      return;
    }
    let module = self.module;
    let later: Vec<(String, ExprId)> = self.names.unchanged[self.current]
      .iter()
      .filter(|name| {
        self.scope.module_variable(self.current, name).is_none()
          && self.names.steady[self.current].binary_search(name).is_ok()
          && !self.names.star_shadowed[self.current].contains(*name)
      })
      .filter_map(|name| {
        let value = module.body.iter().find_map(|stmt| match stmt {
          Stmt::Assign {
            target: hir::AssignTarget::Name(target),
            value,
            augmented: false,
            ..
          } if target == name => Some(*value),
          _ => None,
        })?;
        literal_display(module, value).then(|| (name.clone(), value))
      })
      .collect();
    for (name, value) in later {
      let ty = self.infer_expr(value);
      self.scope.bind_in_module(&name, ty);
    }
  }

  /// Naming and binding (4.2.2): a function looks a global name up when it runs. The names of this module
  /// that may by then hold something else than they do where one is defined at `at`: those bound more than
  /// once, but for one whose every binding is over by there.
  pub(super) fn rebound_after(&self, at: TextRange) -> Vec<String> {
    let mut names = self.rebound_here();
    let over = |name: &String| {
      let last = self.module.last_bound.iter().find(|(bound, _)| bound == name);
      last.is_some_and(|(_, end)| *end <= at.start()) && !self.names.star_shadowed[self.current].contains(name)
    };
    names.retain(|name| !over(name));
    names
  }

  /// The names of the current module that may hold something else by the time a body
  /// defined now runs: those bound more than once, by its own statements or by a star import
  /// and one of them (`from peewee import *` then `class Node(Base)`).
  pub(super) fn rebound_here(&self) -> Vec<String> {
    let mut names = self.module.rebound_names.clone();
    names.extend(self.names.star_shadowed[self.current].iter().cloned());
    names
  }

  /// Records that `class` was changed after it was created.
  /// Class `class` is about to be changed in a way a definition check does not keep: what it
  /// is now, to be put back when the check is over (see [`Undone::log`]).
  pub(super) fn undo_mark_class(&mut self, class: usize) {
    let Some(&mark) = self.undo.marks.last() else {
      return;
    };
    let saved = self.undo.log[mark..]
      .iter()
      .any(|undo| matches!(undo, Undo::Class { id, .. } if *id == class));
    if saved {
      return;
    }
    let info = &self.classes[class];
    self.undo.log.push(Undo::Class {
      id: class,
      opaque: info.opaque,
      handed_on: info.handed_on,
      set_by_name: info.set_by_name,
      why: info.why.clone(),
      attr_why: info.attr_why.clone(),
      volatile: info.volatile.clone(),
      patches: info.patches,
    });
  }

  /// Whether function `id` would be released only where a definition is checked, and is not
  /// one the checked body makes: its body runs, if at all, against a world the check already
  /// takes as forgotten, so releasing it there says nothing the check does not assume, and is
  /// undone after (see `Undone::log`). Not released there, then.
  pub(super) fn released_outside_check(&self, id: usize) -> bool {
    if self.undo.activation_marks.is_empty() {
      return false;
    }
    let info = &self.functions[id];
    info.home_is_module || !self.undo.activations.contains(&info.home)
  }

  /// Function `id` is about to be released where a definition is checked: see
  /// [`TyCheck::undo_mark_class`].
  pub(super) fn undo_mark_function(&mut self, id: usize) {
    let Some(&mark) = self.undo.marks.last() else {
      return;
    };
    let saved = self.undo.log[mark..]
      .iter()
      .any(|undo| matches!(undo, Undo::Function { id: saved, .. } if *saved == id));
    if !saved {
      let released = self.functions[id].released;
      self.undo.log.push(Undo::Function { id, released });
    }
  }

  /// Something is about to be added to a list a definition check does not keep: see
  /// [`TyCheck::undo_mark_class`].
  pub(super) fn undo_mark_added(&mut self, undo_released_after_import: Option<usize>, unrun: Option<usize>) {
    if self.undo.marks.is_empty() {
      return;
    }
    if let Some(id) = undo_released_after_import {
      self.undo.log.push(Undo::ReleasedAfterImport(id));
    }
    if let Some(id) = unrun {
      self.undo.log.push(Undo::ImportedUnrun(id));
    }
  }

  /// The definition check that began at the last mark is over: the classes and functions it
  /// changed are put back as they were, in reverse order (see [`Undone::log`]).
  fn undo_definition(&mut self) {
    if let Some(mark) = self.undo.activation_marks.pop() {
      self.undo.activations.truncate(mark);
    }
    let Some(mark) = self.undo.marks.pop() else {
      return;
    };
    let undone: Vec<Undo> = self.undo.log.drain(mark..).collect();
    if !undone.is_empty() {
      self.remembering.world_epoch += 1;
    }
    for undo in undone.into_iter().rev() {
      match undo {
        Undo::Class {
          id,
          opaque,
          handed_on,
          set_by_name,
          why,
          attr_why,
          volatile,
          patches,
        } => {
          let info = &mut self.classes[id];
          info.opaque = opaque;
          info.handed_on = handed_on;
          info.set_by_name = set_by_name;
          info.why = why;
          info.attr_why = attr_why;
          info.volatile = volatile;
          info.patches = patches;
        }
        Undo::Function { id, released } => self.functions[id].released = released,
        Undo::ReleasedAfterImport(id) => self.released_after_import.retain(|queued| *queued != id),
        Undo::ImportedUnrun(id) => {
          self.imports.unrun.remove(&id);
        }
      }
    }
  }

  fn patch_class(&mut self, class: usize) {
    self.undo_mark_class(class);
    self.classes[class].patches += 1;
    self.remembering.world_epoch += 1;
  }

  /// Records that `module.attr` was given something else from outside the module: a
  /// function of the project it held may no longer be what calls through the name reach.
  pub(super) fn note_replaced(&mut self, module: &str, attr: &str) {
    // The module being run as a script.
    let module = if module == "__main__" {
      self.index.name(self.current).to_string()
    } else {
      module.to_string()
    };
    let module = module.as_str();
    if self.index.module(module).is_none() {
      return;
    }
    if let Some(Ty::Function { id, .. }) = self.lookup_attribute(&Ty::Module(module.into()), attr) {
      self.functions[id].replaced = true;
      self.remembering.world_epoch += 1;
      self.remembering.function_epoch += 1;
    }
  }

  /// Whether `base`, a base class expression, names a builtin class: a class whose metaclass
  /// is `type`.
  fn names_builtin_class(&self, base: ExprId) -> bool {
    let Expr::Name(name) = &self.module.exprs[base] else {
      return false;
    };
    let builtin = matches!(
      name.as_str(),
      "object"
        | "int"
        | "float"
        | "complex"
        | "str"
        | "bytes"
        | "bytearray"
        | "list"
        | "tuple"
        | "dict"
        | "set"
        | "frozenset"
        | "BaseException"
    ) || name.ends_with("Error")
      || name.ends_with("Exception")
      || name.ends_with("Warning");
    builtin && self.scope.lookup(name).is_none() && !self.module.bound_names.contains(name)
  }

  /// Whether an instance of `class` passes `isinstance(object, target)`, when that is known.
  pub(super) fn is_instance_of(&self, class: usize, target: usize) -> Option<bool> {
    // Its metaclass's `__instancecheck__` decides, for anything but an object of `target`
    // itself (3.3.4).
    if class != target && self.metaclass_hook(target, "__instancecheck__").is_some() {
      return None;
    }
    match self.is_subclass(class, target) {
      Some(false) if self.classes[target].checks_instances => None,
      known => known,
    }
  }

  /// The names class `class` and its bases have, as `dir()` lists them, less those every
  /// class gets from `object` (and the class statement), which are not listed: what the
  /// classes' bodies bound and what has been set on them on this path, less what was deleted.
  /// Sorted, as `dir()` sorts them. `None` where they are not all known: something not
  /// followed may have given the class others, or answers for its attributes (a base from
  /// outside the project, a metaclass's `__dir__` or `__getattr__`).
  pub(super) fn class_names(&self, class: usize) -> Option<Vec<String>> {
    let info = &self.classes[class];
    if self.is_opaque(class) {
      return None;
    }
    for base in &info.mro {
      let base = &self.classes[*base];
      if base.outside || base.replaced || base.handed_on || base.set_by_name {
        return None;
      }
    }
    if ["__dir__", "__getattr__", "__getattribute__"]
      .iter()
      .any(|hook| self.metaclass_hook(class, hook).is_some())
    {
      return None;
    }
    // Given values under names not known: which names, is not known.
    if info.mro.iter().any(|base| self.given_by_name(*base).is_some()) {
      return None;
    }
    let written = self.scope.class_attrs();
    let mut names = std::collections::BTreeSet::new();
    for base in &info.mro {
      let mut own: std::collections::BTreeSet<String> = self.classes[*base].attrs.keys().cloned().collect();
      for ((owner, name), value) in written.iter() {
        if owner != base {
          continue;
        }
        match value {
          Ty::Never => own.remove(name),
          _ => own.insert(name.clone()),
        };
      }
      names.extend(own);
    }
    Some(names.into_iter().collect())
  }

  /// The method of the project's that the metaclass of class `class` has under `name`, which
  /// the operation `name` is for runs when it is applied to the class (data model 3.3): its
  /// `__instancecheck__` for `isinstance(obj, class)`, say.
  pub(super) fn metaclass_hook(&self, class: usize, name: &str) -> Option<usize> {
    let metaclass = self.classes[class].metaclass?;
    match self.class_attribute(metaclass, name)? {
      Ty::Function { id, .. } => Some(*id),
      _ => None,
    }
  }

  /// Whether an instance of `class` is an instance of `target`, when that is certain either way.
  pub(super) fn is_subclass(&self, class: usize, target: usize) -> Option<bool> {
    let info = &self.classes[class];
    if info
      .mro
      .iter()
      .any(|base| self.classes[*base].replaced || self.classes[*base].handed_on)
    {
      // What it inherits from may have been changed.
      None
    } else if info.mro.contains(&target) {
      Some(true)
    } else if self.bases_hidden(class) {
      // It may inherit from `target` through a base we cannot see.
      None
    } else {
      Some(false)
    }
  }

  /// Whether `ty`, one of several things a value may be, is certainly true, by what it is rather than
  /// by what it holds now or is declared to be.
  pub(super) fn certainly_true(&self, ty: &Ty) -> bool {
    !self.scope.heap.is_declared(ty)
      && (matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Str(_) | Ty::Bool(_)) && ty.truthiness() == Some(true)
        || self.exact_instance(ty).is_some_and(|class| self.objects_are_true(class)))
  }

  /// What `ty` may be where it is falsy. An object is truthy where its class defines neither
  /// `__bool__` nor `__len__` (3.3.1), as one declared to be of such a class is taken to be: what is
  /// left then rests on that.
  fn falsy_part(&self, ty: &Ty) -> Ty {
    let part = ty.part_that_may_be(false);
    let Ty::Union(members) = &part else {
      return part;
    };
    let truthy = |member: &Ty| {
      if !self.scope.heap.is_declared(member) {
        return self.certainly_true(member);
      }
      if let Ty::StubInstance(stub, _) = self.scope.heap.load(member.undeclared().0) {
        let lacks = |name| self.stdlib.class_defines(stub.id, name) == Some(false);
        return lacks("__bool__") && lacks("__len__");
      }
      self
        .class_of(member.undeclared().0)
        .is_some_and(|class| self.objects_are_true(class))
    };
    let kept: Vec<Ty> = members.iter().filter(|member| !truthy(member)).cloned().collect();
    if kept.is_empty() || kept.len() == members.len() {
      return part;
    }
    if members.iter().any(|member| self.scope.heap.is_declared(member) && !kept.contains(member)) {
      self.relied.on_declared.set(true);
    }
    Ty::union(kept)
  }

  /// Whether the value `ty` of `expr`, just inferred, is truthy, when that is known: from
  /// the value, or from how it was worked out (`flag and x is not None` with `x` being
  /// `None` is falsy, whatever `flag` is).
  pub(super) fn truth_of(&mut self, expr: ExprId, ty: &Ty) -> Option<bool> {
    let decided = match self.decided_truth.take() {
      Some((decided, truth)) if decided == self.here(expr) => Some(truth),
      _ => None,
    };
    self.truthiness_of(ty).or(decided)
  }
}

/// What each attribute name is given, where `modules` set it on something other than `self`, if
/// every place gives it a literal (see [`Assigned::literals`]).
fn assigned_literals(modules: &[hir::Module]) -> HashMap<String, Ty> {
  let mut given: HashMap<String, Option<Vec<Ty>>> = HashMap::default();
  for (name, value) in modules
    .iter()
    .flat_map(|module| module.attribute_values_not_on_self.iter())
  {
    let ty = value.as_ref().map(|value| match value {
      hir::AttrLiteral::None => Ty::None,
      hir::AttrLiteral::Bool(value) => Ty::Bool(Some(*value)),
      hir::AttrLiteral::Int(value) => Ty::Int(Some(*value)),
      hir::AttrLiteral::Str(value) => Ty::Str(Some(value.clone().into())),
    });
    let entry = given.entry(name.clone()).or_insert(Some(Vec::new()));
    match (entry.as_mut(), ty) {
      (Some(values), Some(ty)) => values.push(ty),
      _ => *entry = None,
    }
  }
  given
    .into_iter()
    .filter_map(|(name, values)| Some((name, Ty::union(values?))))
    .collect()
}

/// For each module, its [`hir::Module::only_read`] names that no file of the project can reach
/// by name: none uses an attribute, imports a name or writes an identifier string of that name,
/// and, for a name a star import would take, none star-imports anything.
fn unchanged_collections(modules: &[Module]) -> Vec<Vec<String>> {
  let mut mentioned: HashSet<&str> = HashSet::default();
  let mut set_outside: HashSet<&str> = HashSet::default();
  let mut star = false;
  for module in modules {
    set_outside.extend(module.assigned_attributes_not_on_self.iter().map(String::as_str));
    mentioned.extend(module.mentioned_names.iter().map(String::as_str));
    star |= !module.names.star_imports.is_empty();
  }
  let hooks_set = set_outside.iter().any(|name| hir::answers_reads(name));
  modules
    .iter()
    .map(|module| {
      module
        .only_read
        .iter()
        .filter(|table| !mentioned.contains(table.name.as_str()) && (!star || hir::is_private(&table.name)))
        // Nor reads a method of its class from it, which may change it.
        .filter(|table| {
          !modules.iter().flat_map(|module| &module.imports_only_read).any(|(name, read)| {
            *name == table.name && read.iter().any(|attr| table.class_defines.contains(attr))
          })
        })
        // Nor gives its class what is read from it, or what answers for that.
        .filter(|table| {
          table.class.as_ref().is_none_or(|class| {
            !hooks_set
              && !table.read.iter().any(|attr| set_outside.contains(attr.as_str()))
              && !modules.iter().any(|module| module.modules_as_values.binary_search(class).is_ok())
          })
        })
        .map(|table| table.name.clone())
        .collect()
    })
    .collect()
}

/// For each module, its [`hir::Module::bound_once`] names that no file sets from outside: none
/// assigns or deletes an attribute of that name on anything but `self`, or names it in a string
/// (`setattr(module, "NAME", ...)`, `mock.patch("pkg.module.NAME")`), and none sets module
/// attributes under names not known.
/// Whether `expr` is a literal, or a display (tuple, list, set, dict) of literals and of displays
/// of them: what it makes is the same wherever it is evaluated.
fn literal_display(module: &Module, expr: ExprId) -> bool {
  match &module.exprs[expr] {
    Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) | Expr::None | Expr::Bytes => true,
    Expr::Tuple(items) | Expr::List(items) | Expr::Set(items) => {
      items.iter().all(|item| literal_display(module, *item))
    }
    Expr::Dict(entries) => entries.iter().all(|(key, value)| {
      literal_display(module, *key) && literal_display(module, *value)
    }),
    _ => false,
  }
}

fn steady_names(modules: &[Module], index: &ProjectIndex) -> Vec<std::sync::Arc<[String]>> {
  // Given names by a name not known: through a name that may hold any module, or one that
  // holds a module of the project.
  if modules.iter().any(|module| {
    module.names.sets_module_attributes
      || module
        .names
        .sets_attributes_on_imported
        .iter()
        .any(|imported| index.module(imported).is_some())
  }) {
    return vec![std::sync::Arc::from([]); modules.len()];
  }
  let mut set_outside: HashSet<&str> = HashSet::default();
  for module in modules {
    set_outside.extend(module.assigned_attributes_not_on_self.iter().map(String::as_str));
    set_outside.extend(module.names_in_strings.iter().map(String::as_str));
  }
  modules
    .iter()
    .map(|module| {
      module
        .bound_once
        .iter()
        .filter(|name| !set_outside.contains(name.as_str()))
        .cloned()
        .collect()
    })
    .collect()
}
