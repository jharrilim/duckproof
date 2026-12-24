//! Type inference. Like duckstruct's, it doubles as a partial evaluator: literals keep their
//! values, operators fold, a condition with a known value selects its branch, and a call
//! re-evaluates the callee's body with the argument types so the result is as precise as the
//! inputs.

mod call;
mod class_attrs;
mod collections;
mod decorators;
mod flow;
mod imports;
mod library;
mod load_order;
mod membership;
mod metaclass;
mod names;
mod namespace;
mod ops;
pub(crate) mod strings;
mod summary;
mod unittest;
mod remember;
mod unseen;
mod why;

use crate::hash::{HashMap, HashSet};

use diagnostics::{Diagnostic, DiagnosticBundle, Rule, TextRange, TextSize};
use hir::{
  Annotation, AssignTarget, BinaryOp, BoolOp, CompareOp, DeleteTarget, Expr, ExprId, FunctionDef,
  LiteralValue, Module, ParamKind, Stmt, UnaryOp,
};
use crate::hash::IndexMap;

use crate::heap::Mark;
use crate::project::ProjectIndex;
use crate::scope::{Cause, Declared, Frame, FrameKind, MadeClosures, ModuleSnapshot, Scope, TestedClass};
use crate::signature::{Signature, SignatureParam};
use crate::ty::{self, DescriptorKind, ObjectKind, ObjectRef, Ty};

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
    Ty::External => true,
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
      | "ValueError"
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

/// See [`TyCheck::refusing_none`].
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
/// are declared to have (see [`TyCheck::declared_seen`]).
pub(super) type DeclaredSeen = Vec<(usize, std::rc::Rc<Vec<(String, Ty)>>)>;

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
/// [`TyCheck::undo_log`]).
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
  /// Per module.
  pub diagnostics: Vec<DiagnosticBundle>,
  /// Per module: the inferred signature of every function definition.
  /// What was found with parameters taken to be what they are declared to be, for each module.
  found_as_declared: Vec<Vec<Diagnostic>>,
  /// The function being gone through will be again, with its parameters as they are declared: the
  /// ones defined in it are left for then.
  declared_later: bool,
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
  /// For each enclosing loop, the path states that left its body through `break` / `continue`.
  loop_exits: Vec<Vec<(Scope, bool)>>,
  /// The states in which the body of the loop last inferred was left through `break`, in
  /// its last pass.
  last_breaks: Vec<Scope>,
  /// The dicts, sets and lists `for` loops are going through, innermost last.
  iterating: Vec<Iterated>,
  /// What the enclosing `try` and `with` statements of this body run when it is left through
  /// them: a `finally`, or a context manager's `__exit__`. Innermost last.
  pending: Vec<Pending<'m>>,
  /// For each enclosing loop, how many of `pending` are outside it.
  loop_pending: Vec<usize>,
  /// For each `finally` in `pending`, by its index there, the states in which a `return`,
  /// `break`, `continue` or `raise` left its `try` for it.
  finally_entries: Vec<(usize, Vec<Scope>)>,
  /// For each enclosing statement that may go on after its body is left part way (a `try`
  /// with handlers), the states in which the body was left.
  abandoned: Vec<Vec<Scope>>,
  /// For each `try` with handlers around this point, the states a handler may start from,
  /// recorded statement by statement in its body (see [`TyCheck::record_try_state`]).
  try_states: Vec<TryStates>,
  /// How many `try`s whose handlers catch only `ImportError` are being gone through, and what
  /// has been raised in them (see [`Raises`]).
  raises_watched: usize,
  raises: Raises,
  /// How many function bodies have been followed, or taken from their summaries, so far: a
  /// statement that followed none changed nothing but by its own stores.
  bodies_followed: u64,
  /// Of [`TyCheck::bodies_followed`], those already put down to a statement of a `try` body.
  bodies_attributed: u64,
  /// A statement of a `try` body is being recorded: a body followed counts if it changed, on
  /// any path, what was there when the statement began.
  in_try_statement: bool,
  /// What the enclosing `try` statements would catch, in this body and the calls that led to
  /// it: a failure one of them catches is not reported.
  catching: Vec<CatchFrame>,
  /// A failure was found, on every path to it, that an enclosing `try` catches: the rest of
  /// that `try`'s body does not run.
  caught: Option<usize>,
  /// An expression of the statement being inferred raised, on every path from the start of the
  /// statement: the state where it did. Nothing after it in the statement runs (see
  /// [`TyCheck::infer_stmt`]).
  stopped: Option<Box<Scope>>,
  /// How many stores were kept for handlers then (see [`crate::heap::stores_held`]).
  stopped_held: usize,
  /// How deep in conditions the statement being inferred began, and in which run of a body.
  /// `None` for one of several things it may do (see [`TyCheck::as_one_of_several`]).
  statement_began: Option<(u32, u32)>,
  /// While a `__getattr__`, a property's getter or a descriptor's `__get__` is followed (see
  /// [`TyCheck::follow_read_hook`], [`TyCheck::or_getattr`]): for each `raise` statement
  /// reached, whether it raises `AttributeError`.
  raised: Option<Vec<Raised>>,
  /// Why the last call skipped as [`call::Skipped::NotRun`] was, for `--why`.
  skipped_because: &'static str,
  /// Calls followed to their end, remembered to be taken again; see `remember.rs`.
  remembered: remember::RememberedCalls,
  /// How often that paid.
  remember_stats: remember::RememberStats,
  /// Counts changes to what the checker knows of classes and functions (a class patched, a
  /// function altered, what a class holds committed or made volatile): a call during which it
  /// moves is not remembered.
  world_epoch: u64,
  /// Counts changes to what the checker knows of functions (one altered, replaced or
  /// released): a remembered call is not taken again once it moves.
  function_epoch: u64,
  /// While calls are being remembered, how many recordings are open, and every function a
  /// call was made of since the outermost began, followed or cut short.
  recordings: u32,
  reached_log: Vec<crate::FuncId>,
  /// While the outermost call being evaluated runs, the count of tests of unknown outcome
  /// passed outside it: what a `try` around the call started from.
  outer_conditional: u32,
  /// What the body of the call last evaluated yielded, if it was all seen.
  yielded: Option<Ty>,
  /// What the generator made by the call being dispatched gives, worked out with the
  /// arguments it was called with.
  generated: Option<Ty>,
  /// The call about to be evaluated gives `*args` items of a number not known: the one extra
  /// positional argument is what `*args` is (see `Binding::rest`). Taken where the frame is
  /// made.
  varargs_unknown_length: bool,
  /// Project modules imported where they could not be run (in a call followed, or a loop's
  /// silent passes): they may have run there, and been changed, before they are run here.
  imported_unrun: HashSet<usize>,
  /// For each function, the project modules its body imports that had not run when its
  /// definition was checked: they run there only if the function runs, so they are taken to
  /// have run unseen ([`TyCheck::imported_unrun`]) only if it is released before they run.
  imported_in_body: HashMap<usize, Vec<usize>>,
  /// The functions whose body imports a module by a name not known, found where their
  /// definition was checked: that import is made only where the function runs (8.7), so it
  /// is made where the function is called, or where it is released.
  imports_by_name_in_body: HashMap<usize, library::importlib::Reach>,
  /// The divisor of the division being inferred is a number written out.
  literal_divisor: bool,
  /// What expressions of a decorated definition being run have given already (see
  /// [`TyCheck::evaluate_decorators`]): read again, each gives that.
  given: Vec<Given>,
  /// A generator expression about to be inferred that is gone through where it is written.
  consumed_now: Option<ExprId>,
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
  /// The modules whose namespaces are being handed to code that is not followed.
  handing_namespaces: Vec<usize>,
  /// A generator expression handed to `dict`, which makes a dict of the pairs it gives.
  pairs_wanted: Option<ExprId>,
  /// The dicts of a class the standard library builds on `dict` (`collections.defaultdict`,
  /// `collections.OrderedDict`), by object: their class, and what a `defaultdict` calls for a
  /// key it does not hold. Fixed when the dict is made; a dict not here is a `dict`.
  pub(super) dict_kinds: HashMap<crate::ty::ObjId, DictKind>,
  /// What `reversed(seq)` was last given, a tuple, and its items last first: a `for` statement
  /// whose iterator that call makes takes them in turn (see `TyCheck::infer_for`).
  pub(super) reversed_items: Option<(ExprId, Vec<Ty>)>,
  /// A generator expression handed to `any` (`true`) or `all` (`false`), which go through it
  /// only until an item is that truthy.
  stops_when: Option<(ExprId, bool)>,
  /// The comprehension being gone through stops (as `stops_when` says) after an element that
  /// may decide.
  stopping: Option<bool>,
  /// An `object.__dict__` that is only read where it is written: gone through, indexed, or
  /// asked for its items. What the object holds, which nothing can change through it.
  reading_dict: Option<ExprId>,
  /// A builtin being called was handed something that cannot be gone through: the call
  /// raises.
  consumed_not_iterable: bool,
  /// The arguments of the builtin being called that may not be `None` (see
  /// [`library::refuses_none`]), until one is found to be.
  refusing_none: Option<RefusingNone>,
  /// The call being inferred is handed straight to a builtin that goes through what it gives.
  generator_now: bool,
  /// The call being awaited where it is made (`await f(x)`), with the module it is written
  /// in: a coroutine function it calls runs then, rather than being left for later.
  awaited_call: Option<(usize, ExprId)>,
  /// The awaited call ran a coroutine function's body: what it gave is what awaiting gives.
  awaited_followed: bool,
  /// The next [`TyCheck::call_value`] is awaited (`async with` entering or leaving): a
  /// coroutine function runs then.
  awaiting_value: bool,
  /// The last coroutine made: the module and the call that made it, and the function's name.
  coroutine_made: Option<(usize, ExprId, String)>,
  /// The statements that are a call of something not known where they were gone through.
  calls_not_known: HashSet<(usize, ExprId)>,
  /// Whether any file defines a coroutine function.
  defines_coroutines: bool,
  /// The statements that are a call, by module: the name of the coroutine function whose coroutine each
  /// makes and drops, or `None` where one was found to do something else.
  pub(crate) calls_dropped: crate::hash::IndexMap<(usize, ExprId), Option<String>>,
  /// Whether some path of the call last evaluated returned, rather than raised.
  last_call_returned: bool,
  /// The statement just inferred is a call that gave nothing known: one that is not followed.
  unfollowed_call: bool,
  /// The expression just inferred is known to be truthy or falsy, though its value is not.
  decided_truth: Option<(ExprId, bool)>,
  /// The attribute just read, in a definition, is one the object gets from its class, whose
  /// value there now would decide a test of it: what that value's truthiness is. The value is
  /// forgotten, since the body runs later, but only a change to the class can make it other.
  forgotten_truth: Option<(ExprId, bool)>,
  /// For a project module with a `__getattr__` and a name it was asked for: whether that
  /// `__getattr__` raises on every path for the name.
  getattr_raises: std::cell::RefCell<HashMap<(usize, String), bool>>,
  /// What a module's `__getattr__` last gave for a name, asked as for `getattr_raises`: what
  /// reading the name from the module gives (3.3.2.1).
  getattr_answers: HashMap<(usize, String), Ty>,
  /// The module and name of the attribute being read, when the module is still running and
  /// has not yet bound the `__getattr__` it has further down: Python does not ask it.
  getattr_not_yet: Option<(usize, String)>,
  /// Greater than zero while a function body is being re-evaluated for a call.
  call_depth: u32,
  /// The calls being followed, innermost last: each function, and what it was handed.
  running: Vec<(usize, Vec<Ty>)>,
  next_activation: u32,
  /// Greater than zero during a pass whose diagnostics a later pass will repeat.
  quiet: u32,
  /// How many times a loop has not settled, and everything was forgotten; see
  /// [`TyCheck::infer_loop`].
  lost_track: u32,
  /// The classes whose bodies are being inferred, innermost last.
  class_stack: Vec<usize>,
  /// Functions handed to code not followed that runs them only once every module is imported
  /// (see [`TyCheck::runs_after_import`]), to be released then.
  released_after_import: Vec<usize>,
  /// The classes that have been given values under names not known (see [`GIVEN_BY_NAME`]), on
  /// some path: only these need asking.
  pub(super) given_by_name_seen: HashSet<usize>,
  /// What [`GIVEN_FROM`] has been for each of those classes, in any run of any module: what it
  /// may be where one of those runs may have been done again.
  pub(super) given_from_ever: HashMap<usize, Ty>,
  /// While a function's definition is checked: what was there before the check changed a
  /// class or function of the program, by the level of definitions it is in (see
  /// [`TyCheck::undo_mark`]). The body does not run when it is defined (8.7), so what it would
  /// do is undone once the check is over.
  undo_log: Vec<Undo>,
  /// Where in `undo_log` each definition being checked began, outermost first.
  undo_marks: Vec<usize>,
  /// The bodies begun while a definition is checked, the checked body included: a function
  /// whose home is one of them is one the body makes (see `release_function`).
  checked_activations: Vec<u32>,
  /// Where in `checked_activations` each definition being checked began.
  checked_marks: Vec<usize>,
  /// Whether every module has run, and the tests with them.
  modules_done: bool,
  /// Statements the piece of work in progress may still infer; see [`TyCheck::with_budget`].
  fuel: u64,
  /// The budget ran out. Everything in progress unwinds without doing more.
  exhausted: bool,
  /// The loops being inferred, innermost last, by number; and the number of each loop, by its
  /// module and the expression it tests or goes through. A loop has the same number each time
  /// it is inferred (a loop in another goes through more than once), so that the state before
  /// a loop that contains it settles.
  loops: Vec<u32>,
  /// The program on each path on which the read in progress raised, and how many calls deep
  /// the read is (see [`TyCheck::going_on_if_raised`]).
  raising_paths: Option<(usize, Vec<Scope>)>,
  loop_numbers: HashMap<(usize, ExprId), u32>,
  /// For each loop being inferred, innermost last: which loop, the run it is in, and how many
  /// runs of each function the current pass through it has started.
  loop_runs: Vec<LoopRuns>,
  /// The activation of a run started in a pass through a loop, by the loop, the run the loop
  /// is in, the function and how many runs of it the pass started before. Each pass gives
  /// the same runs the same activations, as it gives the same loops the same numbers: what
  /// the functions they define close over is then the same frame each time round, rather
  /// than one more each time, and the state before the loop settles.
  pass_activations: HashMap<(u32, u32, usize, u32), u32>,
  /// The name of an object made in a silent pass through a loop, by the loop, the run it is
  /// in, where the object was made and how many objects were made there before in the pass.
  /// Each pass's object is given the name the first pass's got, where the passes are joined:
  /// a loop that makes an object each time round is then not left with one more each pass,
  /// written on the next (through what stands for it), and so never the same twice.
  pass_objects: HashMap<(u32, u32, crate::heap::MadeAt, u32), crate::ty::ObjectRef>,
  /// The function made by evaluating a definition in a run, by the definition and the run's
  /// activation: evaluated again in the same run (in a loop), it is the same function.
  defined_ids: HashMap<(usize, u32), usize>,
  /// The number of the next write to the store (see [`crate::heap::next_write`]) when a run
  /// with each activation first started: what its `def`s make can be in no object written
  /// before.
  activation_writes: HashMap<u32, u64>,
  /// The class made by a class statement in a run, by the statement and the run's activation:
  /// run again in the same run (in a loop, or in a call made again on each pass through one),
  /// it is the same class, as a definition is the same function. Otherwise each pass makes a
  /// new class, and whatever holds the class or its instances across passes holds one more
  /// each time, so that the loop never settles.
  defined_classes: HashMap<(usize, u32), usize>,
  /// The class each class of the library that is held as a class of the project stands for
  /// (`threading.local`, see `library::threading`): what its objects are made of, by the stub
  /// of the library class, and that class back from it.
  library_classes: HashMap<u32, usize>,
  library_class_of: HashMap<usize, Ty>,
  /// Each module's own state as its body left it, before anything else changed it.
  pristine: Vec<Option<ModuleSnapshot>>,
  /// Likewise the closure environments the modules' bodies made.
  made_closures: MadeClosures,
  /// The moments, while the current file is checked, at which a module's body finished:
  /// what it made is from then on to stay as it is. Starts with the moment the file began.
  marks: Vec<Mark>,
  /// The store at each of `marks`, to put back what a program's own code changed.
  mark_heaps: Vec<crate::heap::Heap>,
  /// What modules that have run, and may run again, changed of the objects there were before
  /// they ran: a module imported by a name not known may be one of them, and change those
  /// again. A module whose import raised (5.4.1); for a file that ran as a program of its own,
  /// see `script_runs`.
  run_again_changes: crate::hash::IndexMap<crate::ty::ObjectRef, ()>,
  /// The modules that have run only as a program's own file, as `__main__`, and not since as
  /// an import: imported in a later program, each runs its body then, under its own name, as
  /// a module of its own (5.3, 9.1).
  ran_as_script_only: crate::hash::HashSet<usize>,
  /// What each of those changed, ran as a program: what an import by a name not known may have
  /// it change again, where it could not be run as an import there (see
  /// `TyCheck::run_modules_not_run`).
  script_runs: HashMap<usize, imports::ScriptRun>,
  /// Those of them whose code reads the module's own name, which is all that runs otherwise
  /// imported than as `__main__` (see `imports::reads_own_name`).
  scripts_reading_name: HashSet<usize>,
  /// What the programs checked so far did that lasts only as long as the program (9.1): what
  /// each did to functions (handed them to code not followed, renamed them, ...) and classes
  /// (handed them on, gave them attributes under names not known, ...) that is not followed,
  /// and the names it may have assigned on any class. Each program starts without them; what runs
  /// once every program has (see `TyCheck::infer`) has them all.
  functions_by_programs: HashMap<usize, imports::FunctionHandled>,
  classes_by_programs: HashMap<usize, imports::ClassFacts>,
  /// What was done to each class, as its module's body left it: what each program starts
  /// from (9.1), by class. `None` for one no module's body has finished making.
  class_base: Vec<Option<imports::ClassFacts>>,
  assigned_by_programs: crate::hash::HashSet<String>,
  /// The module-level variables some program left otherwise than the module's body did, by
  /// module and name: not known once every program has run.
  module_writes_by_programs: crate::hash::IndexMap<(usize, String), ()>,
  /// Those a module whose import raised wrote: where it may
  /// run again, imported by a name not known, they are not known.
  run_again_module_writes: crate::hash::IndexMap<(usize, String), ()>,
  /// Likewise what they wrote on classes, by class and name.
  run_again_class_writes: crate::hash::IndexMap<(usize, String), ()>,
  /// What each program wrote on classes, for what is checked once every program has run.
  class_writes_by_programs: Vec<((usize, String), Ty)>,
  /// The closures whose variables some program left otherwise than the body of the module that
  /// made them did, by the run they were kept for: not known once every program has run.
  closures_by_programs: HashSet<u32>,
  /// Those a module whose import raised changed: where it may run again, imported by a name not
  /// known, they are not known.
  run_again_closures: crate::hash::IndexMap<u32, ()>,
  /// What they did to functions and classes that is not followed.
  run_again_did: Vec<std::rc::Rc<imports::RunDid>>,
  /// The modules whose bodies have started running, in any program or a run that may have
  /// been.
  modules_run_before: HashSet<usize>,
  /// The modules whose import raised (5.4.1): not imported, and run again where they are next
  /// imported, but not as programs of their own.
  failed_imports: crate::hash::HashSet<usize>,
  /// What importing each module did, in the program it first ran in: done again where a later
  /// program imports it, which does not run it again (see `TyCheck::import_again`).
  module_runs: Vec<Option<std::rc::Rc<imports::ModuleRun>>>,
  /// The modules the program being checked has imported so far, by running them or doing
  /// again what they did.
  imported_here: crate::hash::HashSet<usize>,
  /// How many imports by a name not known this program has made so far (see
  /// `TyCheck::imported_by_name`): a module whose run made one did what it did from what was
  /// not known there.
  unknown_name_imports: u64,
  /// The unknown reads of the runs this program has made or done again, in order (see
  /// `imports::ReadPath`): a run's record holds those made and done again while it ran.
  carried_reads: Vec<imports::ReadPath>,
  /// The modules that ran in an earlier program and are run again in the program being
  /// checked where it imports them, rather than doing again what they did there: each holds
  /// an object of a module run again here, in place of which that run made another (see
  /// `TyCheck::run_here_again`).
  run_again_here: crate::hash::HashSet<usize>,
  /// The modules being run again in this program, each with what its variables held after its
  /// run in an earlier program.
  run_before_here: HashMap<usize, crate::hash::IndexMap<String, Ty>>,
  /// For each module of the project, the modules that import it.
  importers: std::cell::OnceCell<Vec<Vec<usize>>>,
  /// The modules that have run in the program being checked, in the order they started.
  run_order: Vec<usize>,
  /// The modules run where an import by a name not known may have imported them, and put
  /// back to not having run, with what they changed kept (see `TyCheck::run_modules_not_run`).
  unseen_runs: crate::hash::HashSet<usize>,
  /// Above 0 while those runs are made: nothing is reported from them.
  speculating: u32,
  /// Counts the changes to `imported_here` and `module_runs`.
  imported_generation: u64,
  /// What the modules that ran in an earlier program, and not in this one, changed, as of a
  /// count of `imported_generation`; see `TyCheck::forget_changed_elsewhere`.
  elsewhere_changes: Option<(u64, std::rc::Rc<imports::ElsewhereChanges>)>,
  /// The value of the augmented assignment being inferred: `x + y` standing for `x += y`.
  augmented: Option<ExprId>,
  /// Every class whose attributes have been looked up, in order; see [`FuncInfo::relied_on`].
  consulted: std::cell::RefCell<Vec<usize>>,
  /// Likewise, the functions whose requirements were taken on.
  consulted_functions: std::cell::RefCell<Vec<usize>>,
  /// Something worked out in the statement or expression being inferred used a type taken on
  /// trust from an annotation; see [`Ty::Declared`].
  relied_on_declared: std::cell::Cell<bool>,
  /// What the errors being reported rest on, which may not hold: they are warnings, with this
  /// said of them.
  rests_on: Option<&'static str>,
  /// Set when an argument is found to lack what a parameter needs only by a stub's list of
  /// what an object of the standard library, or a builtin value, has.
  pub(super) relied_on_stub: std::cell::Cell<bool>,
  /// Set when what is said of a value rests on no version of CPython giving its class a name (see
  /// [`TyCheck::never_has`]).
  pub(super) found_never_has: std::cell::Cell<bool>,
  /// Set when what was found about a collection rests on its holding an element: the length
  /// of a list, set or dict is not known, and one that holds nothing breaks no requirement on
  /// its elements.
  pub(super) relied_on_element: std::cell::Cell<bool>,
  /// Whether finding what the call being made calls relied on an annotation (see
  /// `relied_on_declared`), as its arguments are matched to its parameters.
  callee_relied: bool,
  /// How many tests of unknown outcome, loop bodies and definitions the point being inferred
  /// is inside, counted from the call being evaluated: zero where it is reached however the
  /// call goes.
  conditional: u32,
  /// Where `fn_stack` stood when the outermost call being evaluated was entered.
  call_base: usize,
  /// What has been found to fail, for certain, inside the outermost call being evaluated:
  /// the module it is in and the error.
  call_failures: Vec<(usize, Diagnostic)>,
  /// What has been found to fail on some paths, not all, inside the outermost call.
  call_may_fail: Vec<(usize, Diagnostic)>,
  /// The diagnostic being reported is an attribute missing from an object whose class sets it
  /// in a method: missing only until that method runs. On a path that may not be taken, it
  /// says more about when the methods run than about the attribute.
  missing_for_now: bool,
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
  /// The class each `type(name, bases, namespace)` call makes, by where the call is, whether
  /// it is made where a definition is checked on its own, its base and its name. Nothing such
  /// a check does is kept (see [`TyCheck::undo_log`]), so the class it makes, out of a name
  /// and a namespace not known there, is not the one a call followed makes; and a class made
  /// from another base or under another name is another class.
  made_types: HashMap<(usize, ExprId, bool, usize, String), usize>,
  /// The class `type.__new__(M, name, bases, namespace)` made outside a metaclass, by the call
  /// (its module and name), the metaclass and the bases: called again with those, the same
  /// class. Each call of `six.with_metaclass` goes through one such call, for each metaclass.
  types_made_with: HashMap<(usize, ExprId, usize, Vec<usize>), usize>,
  /// The class `type(name, bases, namespace)` made, by the call (its module and name), where
  /// what it inherits from is not known: one that inherits from something not known.
  opaque_types: HashMap<(usize, ExprId), usize>,
  /// While an attribute is updated from itself with a number or string written out (`C.n += 1`),
  /// its name: the value written stays plain if the attribute was (see
  /// [`ClassInfo::impure_writes`]).
  plain_update: Option<String>,
  /// What something found in the statement being inferred relied on that is not proven, though no
  /// annotation says it, as the note for it: a class given attributes under names that are not
  /// known (see [`ClassInfo::set_by_name`]), or a method an object may have something in place of
  /// (see [`TyCheck::note_perhaps_hidden`]).
  relied_on_unseen: std::cell::Cell<Option<&'static str>>,
  /// Calls made through `self` in methods, to be checked when every class is known.
  self_calls: Vec<call::SelfCall<'m>>,
  /// Calls to check for swapped arguments when every class and module is known.
  late_calls: Vec<call::LateCall<'m>>,
  /// The `__del__` methods of the classes defined so far.
  finalizers: Vec<crate::FuncId>,
  /// How many of `finalizers` there were when they were last run after a statement, whether
  /// that run forgot an object it did not lose, and the state it left: run again on it, they
  /// would change nothing.
  finalized: Option<(usize, bool, Box<Scope>)>,
  /// Functions Python calls with what they were handed once an object is collected, or at
  /// exit (`weakref.finalize`): each, with its arguments, the object first for a method.
  collection_hooks: Vec<(crate::FuncId, Vec<Ty>)>,
  /// Modules given names not known, so far: by `setattr`, or through their namespace, under
  /// names not known (see `TyCheck::given_attributes_unseen`).
  pub(super) modules_given_unseen: HashSet<usize>,
  /// Modules that may have been given names not known through `sys.modules`, so far: set on
  /// where read out of it and not known to be that module (under a name not known, through a
  /// method of it, or by code running unseen that sets something on what it reads out of
  /// it). `given_through_sys_modules_all` for any module, from then on. A module is rarely
  /// given names this way: what it lacks is still said, as a warning.
  pub(super) given_through_sys_modules: HashSet<usize>,
  pub(super) given_through_sys_modules_all: bool,
  /// Each function as its `def` last made it, for what refers to it by its id alone (a
  /// property's setter, read as `fset`).
  function_values: HashMap<crate::FuncId, Ty>,
  /// For each of `collection_hooks`, the store as running it last left it: run again on that
  /// same store, it would change nothing.
  collection_hooks_left: Vec<usize>,
  /// Functions that have been looked up through a class rather than an object: what they
  /// are called on need not be an instance of the class.
  pub(super) unbound: std::cell::RefCell<HashSet<usize>>,
  /// Where a method, called and followed, read an attribute of the object it was called on and
  /// the read was not found to fail: the module, and where the attribute's name ends. The object
  /// had it, or it is not known whether it did.
  pub(super) answered_on_self: HashSet<(usize, TextSize)>,
  /// The classes that, or an object of which, the project's own code sets attributes on under
  /// names that are not known (`setattr(obj, name, value)`, `obj.__dict__.update(values)`), or
  /// hands to a function of the project that is not followed. Code outside the project is not
  /// counted: nothing says that it sets any. Nor is an object not known at all, which most projects
  /// of some size set attributes on so somewhere: it would put every class in doubt.
  pub(super) given_unseen_names: HashSet<usize>,
  /// The text of each module.
  pub(super) sources: &'m [String],
  /// See [`TyCheck::nothing_has`]: what was found of each name asked about.
  known_nowhere: std::cell::RefCell<HashMap<String, bool>>,
  /// What is being reported is so whatever the object is, so that it does not rest on the type it
  /// was declared to be of.
  whatever_it_is: bool,
  /// See `Analysis::read_of_tested`.
  pub(super) read_of_tested: HashMap<usize, HashSet<AttributeRead>>,
  /// The same where the class was not known yet, by the module and the name it is bound to there.
  pub(super) read_of_named: HashMap<(usize, String), HashSet<AttributeRead>>,
  /// The same of the standard library's modules and classes, by name (`json`, `threading.Thread`).
  pub(super) given_unseen_stubs: HashSet<String>,
  /// Names worked out, not written where they are used, that something is given an attribute under.
  pub(super) given_names_worked_out: HashSet<String>,
  /// What a call hands on goes to a function of the project's that ran without being followed (see
  /// `TyCheck::unevaluated`), until its arguments are given up on.
  pub(super) handing_to_project: bool,
  /// Every attribute name any file of the project assigns on anything.
  pub(super) assigned_attributes: HashSet<String>,
  /// The same, not counting those assigned on `self`.
  pub(super) assigned_not_on_self: HashSet<String>,
  /// For the call about to be followed: what `isinstance` tests found of the objects given by
  /// name, by the parameter each is bound to. Taken when the body starts.
  pub(super) entry_class_tests: Vec<(String, Vec<(usize, bool)>)>,
  /// For each name in [`TyCheck::assigned_not_on_self`], what it is ever given there, when each
  /// place gives it a literal: what an object or class not known to have it may hold under it,
  /// if anything was set. A name given anything else somewhere is not here.
  pub(super) assigned_literals: HashMap<String, Ty>,
  /// Of those, the ones that code run so far may have assigned on a class: those of each
  /// module-level statement that has run, of every module that has run (a function can be
  /// called only once the statement that defines it has run), and of each module that may have
  /// run unseen. What the file nothing imports that is being run assigns is apart, in
  /// `assigned_by_entry`: no other file's program runs it.
  pub(super) assigned_so_far: HashSet<String>,
  /// See `assigned_so_far`.
  pub(super) assigned_by_entry: HashSet<String>,
  /// The file nothing imports that is being run, if one is.
  pub(super) entry: Option<usize>,
  /// The modules imported somewhere with a block for running as the program, and the block,
  /// to be gone through once every program has run (see `TyCheck::check_main_blocks`).
  pub(super) main_blocks: Vec<(usize, &'m [hir::Stmt])>,
  /// Counts the changes to `assigned_so_far` and `assigned_by_entry`, for what was worked out
  /// from them to be redone.
  pub(super) assigned_generation: u64,
  /// Whether the project assigns `__class__` anywhere: an object may then be of a class other
  /// than the one it was made of.
  pub(super) class_reassigned: bool,
  /// Those assigned on `self` other than by a method on its own first parameter.
  pub(super) assigned_on_self_outside_methods: HashSet<String>,
  /// For each module, the names a star import bound that a statement of the module also
  /// binds: rebound, though the module's own statements bind them once.
  pub(super) star_shadowed: Vec<Vec<String>>,
  /// For each module, its names bound once to a dict, list or set that nothing in the project
  /// changes: its own file only reads from them, and no other file names them (see
  /// [`hir::Module::only_read`]).
  pub(super) unchanged_collections: Vec<Vec<String>>,
  /// For each module, its [`hir::Module::bound_once`] names no file of the project sets as an
  /// attribute or names in a string: what they hold when a body runs is what they were bound to.
  pub(super) steady_names: Vec<Vec<String>>,
  /// Attribute names asked about with `hasattr(object, "name")`, anywhere in the project.
  pub(super) probed: HashSet<String>,
  /// Statements inferred so far, in all.
  work: u64,
  /// Of those, the ones inferred for the definitions of the file being checked.
  definition_work: u64,
  /// The same for going through bodies once more with their parameters as they are declared: it
  /// takes nothing from what finds errors.
  declared_work: u64,
  /// For each module, what its imports under `if TYPE_CHECKING:` bind (see [`TyCheck::type_only`]).
  type_only_imports: Vec<std::cell::OnceCell<HashMap<String, imports::TypeOnly>>>,
  /// The names each module reads attributes under, once asked for (see
  /// [`TyCheck::reads_attribute`]).
  attributes_read: Vec<std::cell::OnceCell<HashSet<String>>>,
  /// A body is being gone through with its parameters as they are declared.
  as_declared: bool,
  /// How many `except` handlers are running: inside one, and in what it calls, `sys.exc_info()`
  /// gives the exception it handles. See `Scope::handling_floor`.
  pub(super) handling: u32,
  /// The functions that are to be gone through as they are declared once every module has run (see
  /// [`TyCheck::check_function_as_declared`]).
  to_check_as_declared: Vec<ToCheckAsDeclared<'m>>,
  /// The functions written in each class, once every module has run; and from then on, what the
  /// objects of each class are declared to have, as it is asked for (see
  /// [`TyCheck::attributes_declared`]).
  methods_of: Option<HashMap<usize, Vec<usize>>>,
  attributes_declared: std::cell::RefCell<HashMap<usize, std::rc::Rc<Vec<(String, Ty)>>>>,
  /// What builtin functions (under no class) and methods of builtin classes take, as they are asked
  /// for (see [`TyCheck::builtin_rejects`]).
  builtin_signatures: std::cell::RefCell<HashMap<&'static str, HashMap<String, Option<call::Signatures>>>>,
  /// What each assignment to an attribute of the object a method is called on gives, by module and
  /// where it is written; `None` where that is not known.
  attributes_assigned: HashMap<(usize, TextSize), Option<Ty>>,
  /// The same, for a method gone through as it is declared: what it gives where that rests on what
  /// its parameters are declared to be (`self.out = out or sys.stdout`).
  attributes_assigned_declared: HashMap<(usize, TextSize), Option<Ty>>,
  /// For each attribute name set on something other than `self`, each place it is set: the module,
  /// and where the object starts (`None` for a way of setting it not followed here, `del` or
  /// `setattr`).
  stores_not_on_self: HashMap<String, Vec<(usize, Option<TextSize>)>>,
  /// What the object is at each of those places, as gone through: the classes of the project it
  /// may be an object of, or the class itself, `None` where it may be anything.
  stored_on: HashMap<(usize, TextSize), Option<Vec<usize>>>,
  /// The same, for a function gone through as it is declared.
  stored_on_declared: HashMap<(usize, TextSize), Option<Vec<usize>>>,
  /// While a function is gone through as it is declared, what it was told objects of each class
  /// it asked about are declared to have (see [`TyCheck::attributes_declared`]): it is gone
  /// through again if that is no longer so once the others have been.
  /// Where the function being gone through as it is declared recorded what an assignment gives
  /// (in `attributes_assigned_declared` and `stored_on_declared`): forgotten before it is gone
  /// through again, which may know more.
  pub(super) declared_writes: Vec<(usize, TextSize)>,
  /// Of those, the places whose values a function gone through again has not yet replaced.
  pub(super) declared_replacing: HashSet<(usize, TextSize)>,
  /// How many type aliases deep the annotation being resolved is (see
  /// [`TyCheck::resolve_alias`]).
  alias_depth: std::cell::Cell<u32>,
  /// What [`TyCheck::type_alias`] found, by module and name.
  type_aliases_found: std::cell::RefCell<HashMap<(usize, String), Option<AliasAt>>>,
  /// With `--why`: what each expression last gave, by module, to say where an unknown value
  /// came from (see [`TyCheck::note_value_origin`]).
  explained_values: HashMap<(usize, ExprId), Ty>,
  /// With `--why`: where the value a variable was last given that is not known came from, by
  /// module, function and name: the expression, and what it was.
  value_origins: HashMap<(usize, Option<crate::FuncId>, String), (TextRange, String)>,
  pub(super) declared_seen: std::cell::RefCell<Option<DeclaredSeen>>,
  /// Those of them, by class, that are what some assignment was worked out to give.
  attributes_made: std::cell::RefCell<HashSet<(usize, String)>>,
  /// The attributes a method of any class sets on its object, once every class is known.
  set_on_first: HashSet<String>,
  /// An object with such an attribute is held where a body is gone through as it is declared.
  held_made: std::cell::Cell<bool>,
  /// Whether, in the body being gone through, some value came by way of something not proven and
  /// was kept (see [`TyCheck::assign`]): what rests on such a value says that it may.
  held_unseen: std::cell::Cell<bool>,
  /// Functions waiting to be released; see [`TyCheck::release_function`].
  release_queue: Vec<usize>,
  releasing: bool,
  /// Why the last call that would have been followed was not; see [`call::Cut`].
  cut: Option<call::Cut>,
  /// What the summary applied for the last call not followed says it may return.
  summarized: Option<Ty>,
  /// How many calls from code not itself in a call are being followed, each to be put back
  /// as it was if its budget runs out.
  restoring: u32,
  /// The functions handed to code not followed since the call that may be put back started.
  released_in_call: Vec<usize>,
  /// Project modules that have run, in the order they ran: those that ran since a state was
  /// taken are put back with it (see `TyCheck::put_back_scope`).
  modules_run: Vec<usize>,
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
        functions.extend(setter.iter().chain(deleter.iter()).copied());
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
/// (`call::NESTED_CALL_COST`): enough for the getter, and not for what it calls.
const GETTER_BUDGET: u64 = 150;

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
      found_as_declared: vec![Vec::new(); count],
      declared_later: false,
      signatures: vec![Vec::new(); count],
      qualname: Vec::new(),
      functions: Vec::new(),
      classes: Vec::new(),
      held_by_classes: Default::default(),
      scope: Scope::default(),
      fn_stack: Vec::new(),
      loop_exits: Vec::new(),
      last_breaks: Vec::new(),
      iterating: Vec::new(),
      pending: Vec::new(),
      loop_pending: Vec::new(),
      finally_entries: Vec::new(),
      abandoned: Vec::new(),
      try_states: Vec::new(),
      raises_watched: 0,
      raises: Raises::default(),
      bodies_followed: 0,
      bodies_attributed: 0,
      in_try_statement: false,
      catching: Vec::new(),
      caught: None,
      stopped: None,
      stopped_held: 0,
      statement_began: None,
      raised: None,
      skipped_because: "it could not be followed",
      remembered: Default::default(),
      remember_stats: Default::default(),
      world_epoch: 0,
      function_epoch: 0,
      recordings: 0,
      reached_log: Vec::new(),
      outer_conditional: 0,
      yielded: None,
      generated: None,
      varargs_unknown_length: false,
      last_call_returned: true,
      unfollowed_call: false,
      decided_truth: None,
      forgotten_truth: None,
      consumed_now: None,
      run_through: HashSet::default(),
      given: Vec::new(),
      held_generators: HashMap::default(),
      running_later: 0,
      modules_replaced: Default::default(),
      handing_namespaces: Vec::new(),
      dict_kinds: HashMap::default(),
      reversed_items: None,
      stops_when: None,
      stopping: None,
      pairs_wanted: None,
      reading_dict: None,
      consumed_not_iterable: false,
      refusing_none: None,
      literal_divisor: false,
      imported_unrun: HashSet::default(),
      imported_in_body: HashMap::default(),
      imports_by_name_in_body: HashMap::default(),
      generator_now: false,
      awaited_call: None,
      awaited_followed: false,
      awaiting_value: false,
      defines_coroutines: modules.iter().any(|module| module.defines_coroutines),
      coroutine_made: None,
      calls_dropped: Default::default(),
      calls_not_known: Default::default(),
      getattr_raises: std::cell::RefCell::new(HashMap::default()),
      getattr_answers: HashMap::default(),
      getattr_not_yet: None,
      call_depth: 0,
      running: Vec::new(),
      // A module's frame has the module's index as its activation.
      next_activation: count as u32,
      quiet: 0,
      lost_track: 0,
      class_stack: Vec::new(),
      released_after_import: Vec::new(),
      given_by_name_seen: HashSet::default(),
      given_from_ever: HashMap::default(),
      undo_log: Vec::new(),
      undo_marks: Vec::new(),
      checked_activations: Vec::new(),
      checked_marks: Vec::new(),
      modules_done: false,
      fuel: MODULE_STATEMENT_BUDGET,
      exhausted: false,
      loops: Vec::new(),
      raising_paths: None,
      loop_numbers: HashMap::default(),
      loop_runs: Vec::new(),
      pass_activations: HashMap::default(),
      pass_objects: HashMap::default(),
      activation_writes: HashMap::default(),
      defined_ids: HashMap::default(),
      defined_classes: HashMap::default(),
      library_classes: HashMap::default(),
      library_class_of: HashMap::default(),
      pristine: (0..count).map(|_| None).collect(),
      made_closures: MadeClosures::default(),
      marks: Vec::new(),
      mark_heaps: Vec::new(),
      run_again_changes: Default::default(),
      ran_as_script_only: Default::default(),
      script_runs: Default::default(),
      scripts_reading_name: Default::default(),
      functions_by_programs: Default::default(),
      classes_by_programs: Default::default(),
      class_base: Vec::new(),
      assigned_by_programs: Default::default(),
      module_writes_by_programs: Default::default(),
      run_again_module_writes: Default::default(),
      run_again_class_writes: Default::default(),
      class_writes_by_programs: Vec::new(),
      closures_by_programs: Default::default(),
      run_again_closures: Default::default(),
      run_again_did: Vec::new(),
      modules_run_before: HashSet::default(),
      failed_imports: Default::default(),
      module_runs: vec![None; count],
      imported_here: Default::default(),
      unknown_name_imports: 0,
      carried_reads: Vec::new(),
      run_again_here: Default::default(),
      run_before_here: Default::default(),
      importers: Default::default(),
      run_order: Vec::new(),
      unseen_runs: Default::default(),
      speculating: 0,
      imported_generation: 0,
      elsewhere_changes: None,
      augmented: None,
      consulted: std::cell::RefCell::new(Vec::new()),
      consulted_functions: std::cell::RefCell::new(Vec::new()),
      relied_on_declared: std::cell::Cell::new(false),
      rests_on: None,
      callee_relied: false,
      relied_on_stub: std::cell::Cell::new(false),
      found_never_has: std::cell::Cell::new(false),
      relied_on_element: std::cell::Cell::new(false),
      conditional: 0,
      call_base: 0,
      call_failures: Vec::new(),
      call_may_fail: Vec::new(),
      missing_for_now: false,
      speculative: 0,
      made_types: HashMap::default(),
      types_made_with: HashMap::default(),
      opaque_types: HashMap::default(),
      plain_update: None,
      making_class: Vec::new(),
      running_test: false,
      narrowing_held: false,
      partial_passes: Vec::new(),
      comparing: 0,
      setting_up: false,
      relied_on_unseen: std::cell::Cell::new(None),
      self_calls: Vec::new(),
      late_calls: Vec::new(),
      finalizers: Vec::new(),
      finalized: None,
      collection_hooks: Vec::new(),
      function_values: HashMap::default(),
      modules_given_unseen: HashSet::default(),
      given_through_sys_modules: HashSet::default(),
      given_through_sys_modules_all: false,
      collection_hooks_left: Vec::new(),
      unbound: std::cell::RefCell::new(HashSet::default()),
      answered_on_self: HashSet::default(),
      given_unseen_names: HashSet::default(),
      given_unseen_stubs: HashSet::default(),
      sources: &[],
      known_nowhere: Default::default(),
      whatever_it_is: false,
      read_of_tested: HashMap::default(),
      read_of_named: HashMap::default(),
      given_names_worked_out: HashSet::default(),
      handing_to_project: false,
      assigned_attributes: modules
        .iter()
        .flat_map(|module| module.assigned_attributes.iter().cloned())
        .collect(),
      probed: modules
        .iter()
        .flat_map(|module| module.names.probed_attributes.iter().cloned())
        .collect(),
      class_reassigned: modules.iter().any(|module| {
        module
          .assigned_attributes
          .iter()
          .any(|attr| attr == "__class__")
      }),
      entry_class_tests: Vec::new(),
      assigned_not_on_self: modules
        .iter()
        .flat_map(|module| module.assigned_attributes_not_on_self.iter().cloned())
        .collect(),
      assigned_literals: assigned_literals(modules),
      assigned_so_far: HashSet::default(),
      assigned_by_entry: HashSet::default(),
      entry: None,
      main_blocks: Vec::new(),
      assigned_generation: 0,
      assigned_on_self_outside_methods: modules
        .iter()
        .flat_map(|module| module.assigned_on_self_outside_methods.iter().cloned())
        .collect(),
      star_shadowed: vec![Vec::new(); modules.len()],
      unchanged_collections: unchanged_collections(modules),
      steady_names: steady_names(modules, index),
      work: 0,
      definition_work: 0,
      declared_work: 0,
      type_only_imports: (0..count).map(|_| std::cell::OnceCell::new()).collect(),
      attributes_read: vec![std::cell::OnceCell::new(); count],
      as_declared: false,
      handling: 0,
      to_check_as_declared: Vec::new(),
      methods_of: None,
      attributes_declared: Default::default(),
      builtin_signatures: Default::default(),
      attributes_made: Default::default(),
      attributes_assigned: HashMap::default(),
      attributes_assigned_declared: HashMap::default(),
      stores_not_on_self: {
        let mut stores: HashMap<String, Vec<(usize, Option<TextSize>)>> = HashMap::default();
        for (index, module) in modules.iter().enumerate() {
          for (attr, at) in &module.attribute_sites_not_on_self {
            stores.entry(attr.clone()).or_default().push((index, *at));
          }
        }
        stores
      },
      stored_on: HashMap::default(),
      stored_on_declared: HashMap::default(),
      declared_seen: std::cell::RefCell::new(None),
      declared_writes: Vec::new(),
      declared_replacing: HashSet::default(),
      alias_depth: std::cell::Cell::new(0),
      type_aliases_found: Default::default(),
      explained_values: HashMap::default(),
      value_origins: HashMap::default(),
      set_on_first: Default::default(),
      held_made: Default::default(),
      held_unseen: Default::default(),
      release_queue: Vec::new(),
      releasing: false,
      cut: None,
      summarized: None,
      restoring: 0,
      released_in_call: Vec::new(),
      modules_run: Vec::new(),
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
      .catching
      .iter()
      .rposition(|frame| frame.catches.catches(rule))
    else {
      return false;
    };
    if certain && self.caught.is_none() && self.reached_from(&self.catching[index]) {
      self.caught = Some(index);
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
    if self.quiet > 0 || self.speculating > 0 || self.stopped.is_some() {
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
      if !wrong_call || self.call_depth > 0 {
        return;
      }
      diagnostic = diagnostic.unproven(
        "a handler here catches the `TypeError` this raises, and the code goes on there",
      );
    }
    if diagnostic.is_error()
      && let Some(note) = self.rests_on
    {
      diagnostic = diagnostic.unproven(note);
    }
    if diagnostic.is_error()
      && self.call_depth == 0
      && let Some(note) = self.relied_on_unseen.get()
    {
      diagnostic = diagnostic.unproven(note);
    }
    // Found using a type that was taken on trust: it holds if the annotation does.
    if diagnostic.is_error() && self.relied_on_declared.get() && !self.whatever_it_is {
      diagnostic = diagnostic.unproven_by_types(self.declared_note());
    }
    if self.call_depth == 0 {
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
        self.call_failures.push((self.current, diagnostic));
      } else if !self.missing_for_now
        && self.speculative == 0
        // A key looked up on some paths only: which paths are taken is often decided by a
        // test of what the dict is (`isinstance(seq, Sequence)`), which is not known.
        && diagnostic.rule != Rule::MissingKey
      {
        self.call_may_fail.push((self.current, diagnostic));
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
    if frame.call_depth == 0 && self.call_depth > 0 {
      // The count was set aside when the call began.
      self.outer_conditional == frame.conditional && self.reached_on_every_path() && callees
    } else {
      self.conditional == frame.conditional && callees
    }
  }

  /// Records that a path leaves the function being inferred here, if it is one of several.
  /// The path raises here.
  fn raise_here(&mut self) {
    // A path that raises does not complete, so it says nothing about what callers must
    // provide for the function to work.
    self.leave_on_some_path();
    self.abandon();
    // Any `finally` around it runs, unless a handler catches what is raised first.
    for (_, entries) in &mut self.finally_entries {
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
    match self.coroutine_made.take() {
      Some((module, call, function)) if (module, call) == at && ty.is_coroutine() => {
        self.calls_dropped.entry(at).or_insert(Some(function));
      }
      // Which function it calls may be known once everything has run.
      _ if *ty == Ty::External && self.defines_coroutines => {
        self.calls_not_known.insert(at);
      }
      _ if matches!(ty, Ty::External | Ty::Error | Ty::Never) => {}
      _ if self.defines_coroutines => {
        self.calls_dropped.insert(at, None);
      }
      _ => {}
    }
  }

  /// The call at `expr`, in module `module`, was found to call function `id` once everything had
  /// run: where it is a statement, a coroutine it makes is dropped (see
  /// [`TyCheck::note_dropped`]).
  pub(super) fn note_dropped_late(&mut self, module: usize, expr: ExprId, id: usize) {
    if self.calls_not_known.contains(&(module, expr)) {
      let name = self.def(id).name.clone();
      self.calls_dropped.entry((module, expr)).or_insert(Some(name));
    }
  }

  fn infer_block(&mut self, stmts: &'m [Stmt]) -> Flow {
    for stmt in stmts {
      self.unfollowed_call = false;
      // Whatever follows is unreachable on this path: it has left, or raised into a handler.
      if self.stopped.is_some() || self.infer_stmt(stmt) == Flow::Exit || self.caught.is_some() {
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
    let outer = self.fuel;
    let limit = if shared { budget.min(outer) } else { budget };
    self.fuel = limit;
    let result = work(self);
    let ran_out = self.exhausted;
    let used = limit - self.fuel;
    self.fuel = if shared { outer - used } else { outer };
    // Still exhausted only if it was the enclosing budget that ran out.
    self.exhausted = shared && ran_out && self.fuel == 0;
    (result, ran_out)
  }

  fn infer_stmt(&mut self, stmt: &'m Stmt) -> Flow {
    // What a statement inside an expression (in a called function) relies on is its own
    // affair, and so is what this one does.
    let outside = self.relied_on_declared.replace(false);
    let unseen_outside = self.relied_on_unseen.replace(None);
    if self.call_depth == 0 {
      // Left by a call nothing was waiting to report for (a decorator, a dunder).
      self.call_failures.clear();
      self.call_may_fail.clear();
    }
    let recording = self.recording_try_states();
    let started = recording.then(|| {
      (
        self.scope.clone(),
        self.bodies_followed,
        self.bodies_attributed,
        self.raises,
      )
    });
    if started.is_some() {
      crate::heap::holding();
    }
    let outer_in_try = match &started {
      Some(_) => std::mem::replace(&mut self.in_try_statement, true),
      None => self.in_try_statement,
    };
    // A class or function statement runs code (a metaclass, decorators) that nothing else
    // places: it is reached through the statement, at the name it binds.
    let site = match stmt {
      Stmt::ClassDef(def) => crate::heap::note_site(self.current, def.name_span),
      Stmt::FunctionDef(def) => crate::heap::note_site(self.current, def.name_span),
      _ => None,
    };
    let began = Some((self.depth(), self.scope.current_frame().activation));
    let outer_began = std::mem::replace(&mut self.statement_began, began);
    let mut flow = self.infer_statement(stmt);
    self.statement_began = outer_began;
    // An expression in it raised: the statement ends where it did, and whatever was worked out
    // as if it went on did not happen.
    if let Some(stopped) = self.stopped.take() {
      self.scope = *stopped;
      crate::heap::unhold(self.stopped_held);
      self.raise_here();
      flow = Flow::Exit;
    }
    crate::heap::restore_site(site);
    self.in_try_statement = outer_in_try;
    if let Some(started) = started {
      self.record_try_state(started);
    }
    // What a finalizer raises is not passed on: Python prints it and goes on (3.3.1).
    let raises = self.raises;
    // `__del__` runs when the last reference to an object goes, which any statement may be.
    // A method of a class of a module sees only its object and what its names reach. Once it
    // has run unseen, every object those reach is lost for good, and nothing written to one
    // since is kept: run again, it does nothing more unless one of its names, a module or
    // closure variable or a class attribute, has been given something else.
    // One that forgot an object only because it may be one of those, without losing it, may
    // forget it again once it is written: then the objects must be as they were too.
    let finalized = self.finalized.as_ref().is_some_and(|(count, forgot, left)| {
      *count == self.finalizers.len()
        && self.finalizers.iter().all(|id| self.functions[*id].home_is_module)
        && self.scope.globals_unchanged_since(left)
        && (!forgot || self.scope.heap.state_mark() == left.heap.state_mark())
    });
    if !self.finalizers.is_empty() && !finalized {
      let forgotten = crate::heap::objects_forgotten();
      for finalizer in self.finalizers.clone() {
        self.run_unseen(finalizer);
      }
      let forgot = crate::heap::objects_forgotten() != forgotten;
      self.finalized = Some((self.finalizers.len(), forgot, Box::new(self.scope.clone())));
    }
    // So does what `weakref.finalize` was given.
    for (at, (hook, args)) in self.collection_hooks.clone().into_iter().enumerate() {
      // One that changes only objects, on the store it last left: nothing to do. One that binds
      // names does not leave its mark on the store.
      let objects_only = self.def(hook).rebinds.is_empty() && self.functions[hook].effects.is_empty();
      if objects_only && self.collection_hooks_left[at] == self.scope.heap.state_mark() {
        continue;
      }
      self.run_collection_hook(hook, &args);
      self.collection_hooks_left[at] = self.scope.heap.state_mark();
    }
    self.raises = raises;
    self.relied_on_declared.set(outside);
    // Inside a call being followed, what this statement went through is what the call does:
    // the call's failure, reported where it is made, rests on it.
    let unseen = self.relied_on_unseen.get().filter(|_| self.call_depth > 0);
    self.relied_on_unseen.set(unseen_outside.or(unseen));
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
    // The same function handed the same values does the same: kept once.
    if !self.scope.is_forgetting() && !self.collection_hooks.contains(&(id, args.clone())) {
      self.collection_hooks.push((id, args));
      self.collection_hooks_left.push(self.scope.heap.state_mark());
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
      (self.fn_stack.len(), self.call_depth, self.scope.frame_count());
    self.try_states.iter().any(|recorded| {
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
    let may_raise_import = self.raises != raises;
    // What this statement followed that no statement inside it is down for.
    let own = (self.bodies_followed - followed) - (self.bodies_attributed - attributed);
    self.bodies_attributed += own;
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
    let at = (self.fn_stack.len(), self.call_depth, self.scope.frame_count());
    for recorded in &mut self.try_states {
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
    if self.exhausted {
      return Flow::Exit;
    }
    self.work += 1;
    self.settle();
    match self.fuel.checked_sub(1) {
      Some(left) => self.fuel = left,
      None => {
        self.exhausted = true;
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
      } => {
        // `x += y` may be answered by `__iadd__`, so it does not show that `x` has `__add__`.
        self.augmented = augmented.then_some(*value);
        if matches!(target, AssignTarget::Tuple(_)) {
          self.runs_through(*value);
        }
        let ty = self.infer_expr(*value);
        self.augmented = None;
        if let AssignTarget::Name(name) = target {
          self.note_value_origin(name, *value, &ty);
        }
        // Working it out raised: nothing is assigned.
        if self.stopped.is_some() {
          return Flow::Exit;
        }
        // `target: T = value`: the value is what it is, whatever it is declared to be.
        if let Some(annotation) = annotation {
          self.declare_attribute(target, annotation);
          let declared = self.resolve(self.current, annotation);
          // Of a descriptor a class holds, the annotation says what reading it gives (3.3.2.2).
          let read_through = is_property(&ty) || self.has_own_get(&ty) || self.stub_descriptor(&ty);
          if !read_through && !self.reads_declared_any(*value) && self.fits(&ty, &declared) == Some(false) {
            let message = format!(
              "`{}` is assigned to a name declared `{annotation}`",
              self.show(&ty)
            );
            self.report(Diagnostic::new(
              Rule::Annotation,
              message,
              self.module.span(*value),
            ));
          }
        }
        // Another name for a parameter (`q = p`): what the body does through it, it does to
        // the parameter. Anything else that holds a parameter can be used to set attributes
        // on it without the checker seeing which parameter they land on.
        if let (AssignTarget::Name(name), Expr::Name(param), false, None) =
          (target, &self.module.exprs[*value], *augmented, annotation)
          && self.scope.is_open_param(param)
        {
          self.assign(target, ty);
          self.scope.copy_class_tests(param, name);
          if !self.scope.alias(name, param) {
            self.note_alias(*value);
          }
          return Flow::Next;
        }
        self.note_alias(*value);
        // Unpacking a parameter iterates over it.
        if let (AssignTarget::Tuple(_), Expr::Name(name)) = (target, &self.module.exprs[*value]) {
          self.scope.constrain_param_elements(name, &Ty::External);
          self.go_through(name, *value, true);
        }
        if matches!(target, AssignTarget::Tuple(_)) {
          self.cannot_go_through(*value, &ty);
        }
        // `C.n += 1`: the attribute updated from itself with a value written out.
        self.plain_update = match (target, &self.module.exprs[*value]) {
          (AssignTarget::Attribute { attr, .. }, Expr::Binary { rhs, .. })
            if *augmented
              && matches!(
                self.module.exprs[*rhs],
                Expr::Int(_) | Expr::Float(_) | Expr::Str(_)
              ) =>
          {
            Some(attr.clone())
          }
          _ => None,
        };
        self.assign(target, ty);
        self.plain_update = None;
        if let (AssignTarget::Name(name), false) = (target, *augmented) {
          self.note_held_test(name, *value);
          // Another name for the same object.
          if let Expr::Name(from) = &self.module.exprs[*value] {
            self.scope.copy_class_tests(from, name);
          }
        }
      }
      Stmt::FunctionDef(def) => {
        // Decorators and defaults are evaluated where the function is defined, in that order.
        let decorators = self.evaluate_decorators(&def.decorators);
        if self.stopped.is_some() {
          return Flow::Exit;
        }
        let defaults = self.evaluate_defaults(&def.params);
        // What the name holds now, in this very body: a property that this definition adds a
        // setter to.
        let previous = self.scope.current_frame().vars.get(def.name.as_str()).cloned();
        // `@mock.patch("module.name")`: in force while the body runs.
        for decorator in &def.decorators {
          if let Expr::Call { callee, .. } = &self.module.exprs[*decorator]
            && let Expr::Call {
              callee: patch,
              args,
              ..
            } = &self.module.exprs[*callee]
          {
            self.note_patch(*patch, args);
          }
        }
        let ty = self.infer_function_def(def);
        self.keep_defaults(&ty, defaults);
        self.bind_decorated(&def.name, ty, decorators, previous);
      }
      Stmt::ClassDef(def) => {
        let decorators = self.evaluate_decorators(&def.decorators);
        if self.stopped.is_some() {
          return Flow::Exit;
        }
        // `metaclass=ABCMeta` is what inheriting from `ABC` comes to: calling the class makes an
        // object of it, and the metaclass changes nothing its body defines.
        let abstract_keyword = def.metaclass_only
          && matches!(def.keywords.as_slice(), [keyword]
            if matches!(self.peek_class(*keyword), Some(Ty::Stub(stub)) if &*stub.name == "abc.ABCMeta"));
        let unknown_bases = def.has_unknown_bases && !abstract_keyword;
        // The bases are evaluated where the class statement is.
        let mut bases = Vec::new();
        let mut opaque = def.has_unknown_bases;
        // The first base listed, if it is a class of the project, and whether any is not.
        let mut first_base = None;
        let mut outside_base = false;
        // Outside bases, other than `unittest.TestCase`.
        let mut other_outside = def.has_unknown_bases;
        // What its bases make of it, apart from what makes it.
        let mut base_checks_instances = false;
        let mut test_case = false;
        // `type` among the bases: a metaclass.
        let mut type_base = false;
        // A base outside the project other than `type`.
        let mut foreign_base = unknown_bases && !def.metaclass_only;
        // A base that is not a class known at all, worked out in the function the class
        // statement is in (`self.widget`): it may be a class of the project.
        let mut unknown_base = false;
        // `dict` among the bases, whether one listed so far holds a dict, and whether every base
        // listed after one that does holds one too: then no class of the project comes after
        // `dict` in the order attributes are found in, where what `dict` defines would hide it.
        let mut dict_base = false;
        let mut after_dict = false;
        // `classmethod` or `staticmethod` among the bases (see `ClassInfo::wraps_function`).
        let mut method_base = None;
        let mut dict_order_kept = true;
        // What each base is, for the metaclass Python picks.
        let mut base_values = Vec::new();
        // What each is, as it is written: `C`, for `C[int]`.
        let mut written: Vec<ExprId> = Vec::new();
        for (position, listed) in def.bases.iter().enumerate() {
          let (base, base_value) = match self.subscripted_class(*listed) {
            Some(class) => class,
            None => (*listed, self.infer_expr(*listed)),
          };
          written.push(base);
          let base = &base;
          base_values.push(base_value.clone());
          match base_value {
            Ty::Class { id, .. } => {
              if position == 0 {
                first_base = Some(id);
              }
              // After `dict` in the order attributes are found in, unless it holds one too.
              match self.classes[id].holds_dict {
                true => after_dict = true,
                false => dict_order_kept &= !after_dict,
              }
              test_case |= self.classes[id].test_case.is_some();
              bases.push(id);
            }
            Ty::Stub(stub) if self.library_base(&stub.name) == Some(library::Base::TestCase) => {
              test_case = true;
              opaque = true;
              outside_base = true;
              foreign_base = true;
              base_checks_instances |= !self.names_builtin_class(*base);
            }
            // An object of a thread's own: as any other, on the thread that uses it. The class
            // is held as a class of the project with nothing in it (see `library::threading`).
            Ty::Stub(stub) if self.library_base(&stub.name) == Some(library::Base::ThreadLocal) => {
              let id = self.library_class(&stub);
              if position == 0 {
                first_base = Some(id);
              }
              dict_order_kept &= !after_dict;
              bases.push(id);
            }
            // Nor does `Generic` add anything but `__dunder__` names.
            Ty::Stub(stub) if self.library_base(&stub.name) == Some(library::Base::Generic) => {}
            // `abc.ABC` is `class ABC(metaclass=ABCMeta): __slots__ = ()`. What it brings is its
            // metaclass, which answers what the class does not have (`register`), and whose
            // `__subclasscheck__` decides what counts as one (3.3.4): as any base from outside.
            // But it gives the class's objects nothing, so what the class defines is what they
            // have: a method of it is the one called on an object declared to be of it.
            Ty::Stub(stub) if &*stub.name == "abc.ABC" => {
              opaque = true;
              foreign_base = true;
              other_outside = true;
              base_checks_instances = true;
            }
            // Every class inherits from `object`; naming it adds nothing.
            _ if matches!(&self.module.exprs[*base], Expr::Name(name) if name == "object" && self.scope.lookup(name).is_none()) =>
              {}
            // `type`, however the value was worked out (`type(unittest.TestCase)`, a name it
            // was bound to): a metaclass.
            ref value if self.names_builtin(*base, "type") || self.is_builtin_type(value) => {
              type_base = true;
              opaque = true;
              outside_base = true;
              other_outside = true;
            }
            // `dict` changes nothing its body writes, and its objects are dicts: what they hold
            // as one is followed (see `ClassInfo::holds_dict`).
            _ if self.names_builtin(*base, "dict") => {
              dict_base = true;
              after_dict = true;
              opaque = true;
            }
            // `classmethod` and `staticmethod` change nothing the body writes; their objects
            // bind the function they hold when read (see `ClassInfo::wraps_function`).
            _ if self.names_builtin(*base, "classmethod") || self.names_builtin(*base, "staticmethod") => {
              let kind = match self.names_builtin(*base, "classmethod") {
                true => DescriptorKind::Class,
                false => DescriptorKind::Static,
              };
              if method_base.is_some_and(|other| other != kind) {
                foreign_base = true;
                outside_base = true;
                other_outside = true;
              }
              method_base = Some(kind);
              opaque = true;
            }
            other => {
              unknown_base |= !matches!(other, Ty::Stub(_)) && self.base_worked_out_here(*base);
              foreign_base = true;
              opaque = true;
              outside_base = true;
              other_outside = true;
              base_checks_instances |= !self.names_builtin_class(*base);
            }
          }
        }
        // Each base listed a class of the project, or `object`, and nothing else given but a
        // metaclass.
        let listed_known = (!unknown_bases || def.metaclass_only)
          && written.iter().zip(&base_values).all(|(base, value)| {
            matches!(value, Ty::Class { .. })
              || matches!(&self.module.exprs[*base], Expr::Name(name) if name == "object" && self.scope.lookup(name).is_none())
          });
        // Held as a dict only when nothing else outside the project is among what it inherits.
        let dict_inherited = dict_base || bases.iter().any(|base| self.classes[*base].holds_dict);
        let holds_dict = dict_inherited
          && dict_order_kept
          && !other_outside
          && !foreign_base
          && !bases
            .iter()
            .any(|base| self.classes[*base].outside || self.classes[*base].reads_hooked);
        // Otherwise `dict` is a base from outside like any other.
        if dict_inherited && !holds_dict {
          foreign_base = true;
          outside_base = true;
          other_outside = true;
        }
        // The same for `classmethod` and `staticmethod`, with nothing else outside the project,
        // nor `dict`, nor the other of them inherited.
        let inherited_kinds: Vec<DescriptorKind> =
          bases.iter().filter_map(|base| self.classes[*base].wraps_function).collect();
        let method_kind = method_base.or_else(|| inherited_kinds.first().copied());
        let wraps_function = method_kind.filter(|kind| {
          !dict_inherited
            && !other_outside
            && !foreign_base
            && inherited_kinds.iter().all(|other| other == kind)
            && !bases
              .iter()
              .any(|base| self.classes[*base].outside || self.classes[*base].reads_hooked)
        });
        if method_kind.is_some() && wraps_function.is_none() {
          foreign_base = true;
          outside_base = true;
          other_outside = true;
        }
        // What a keyword is given (a metaclass, usually) gets the class to do as it likes with,
        // unless it is a metaclass of the project, which is followed as it makes the class.
        let mut metaclass = None;
        let mut keyword_values = Vec::new();
        for keyword in &def.keywords {
          let given = self.infer_expr(*keyword);
          keyword_values.push(given.clone());
          if def.metaclass_only
            && let Ty::Class { id, .. } = &given
          {
            metaclass = Some(*id);
            if self.classes[*id].metatype {
              continue;
            }
          }
          self.escape_expr(*keyword, &given);
        }
        let metatype = !foreign_base
          && (type_base || bases.iter().any(|base| self.classes[*base].metatype))
          && bases
            .iter()
            .all(|base| !self.classes[*base].outside || self.classes[*base].metatype);
        let made_by = self.metaclass_picked(def, &written, &base_values, &keyword_values);
        let site = (std::ptr::from_ref(def) as usize, self.scope.home_activation());
        let id = *self.defined_classes.entry(site).or_insert(self.classes.len());
        opaque |= bases.iter().any(|base| self.classes[*base].opaque);
        let base_checks_instances = base_checks_instances
          || bases
            .iter()
            .any(|base| self.classes[*base].checks_instances);
        // A `metaclass=` that is followed is no base (3.3.3.1): the class has those listed.
        let keyword_followed =
          def.metaclass_only && metaclass.is_some_and(|meta| self.classes[meta].metatype);
        let outside = (def.has_unknown_bases && !keyword_followed)
          || outside_base
          || bases.iter().any(|base| self.classes[*base].outside);
        // Nor is one of the standard library, which adds none (`ABCMeta`).
        let keyword_known = keyword_followed || def.metaclass_only && matches!(keyword_values.as_slice(), [Ty::Stub(_)]);
        let library_bases: Option<Vec<u32>> = match def.keywords.is_empty() && !unknown_bases || keyword_known {
          true => base_values
            .iter()
            .filter_map(|base| match base {
              Ty::Class { .. } => None,
              Ty::Stub(stub) => Some(Some(stub.id)),
              _ => Some(None),
            })
            .collect(),
          false => None,
        };
        let mut unordered = false;
        let mro = match linearize(id, &bases, &self.classes) {
          Some(mro) => mro,
          // Python would reject the class; we just stop claiming to know what it inherits.
          None => {
            opaque = true;
            unordered = true;
            vec![id]
          }
        };
        // Registered before its body is inferred, so its methods know which class they are in.
        let construction_unknown = unknown_bases
          || bases
            .iter()
            .any(|base| self.classes[*base].construction_unknown);
        let trusted = if !outside {
          mro.clone()
        } else {
          let mut trusted = vec![id];
          match first_base {
            // Nothing else is listed, so what it trusts comes next.
            Some(base) if def.bases.len() == 1 => {
              trusted.extend(self.classes[base].trusted.iter().copied());
            }
            Some(base) => trusted.push(base),
            None => {}
          }
          trusted
        };
        let plainly_outside = outside
          && !other_outside
          && def.keywords.is_empty()
          && bases.iter().all(|base| {
            let base = &self.classes[*base];
            !base.outside || base.plainly_outside
          });
        let made = ClassInfo {
          dunder_module: self.dunder_name_here(),
          plainly_outside,
          module: self.current,
          name: def.name.clone(),
          attrs: Default::default(),
          bases: (listed_known && !unordered).then(|| bases.clone()),
          outside,
          trusted,
          replaced: false,
          handed_on: false,
          made_once: self.fn_stack.len() == 1 && self.scope.at_module_level() && self.loop_exits.is_empty(),
          declared: IndexMap::default(),
          declared_in_body: Default::default(),
          says_get: false,
          decorated: def.is_decorated,
          dataclass: false,
          docstring: matches!(
            def.body.first(),
            Some(hir::Stmt::Expr(expr)) if matches!(self.module.exprs[*expr], hir::Expr::Str(_))
          ),
          slots: def.slots.clone().unwrap_or_default(),
          slots_unknown: def.slots_unknown,
          changed_in_project: false,
          mro,
          opaque,
          holds_dict,
          wraps_function,
          library_bases,
          why: None,
          attr_why: HashMap::default(),
          reads_hooked: false,
          getattr_hooked: false,
          writes_hooked: false,
          construction_unknown,
          metaclass: metaclass
            .or_else(|| bases.iter().find_map(|base| self.classes[*base].metaclass)),
          made_by,
          strings: def.strings.clone(),
          plain_values: def.plain_values.clone(),
          volatile: Vec::new(),
          written_in_bodies: Vec::new(),
          metatype,
          set_by_name: false,
          made_by_metaclass: construction_unknown
            && (!unknown_bases || def.metaclass_only)
            && bases.iter().all(|base| {
              let base = &self.classes[*base];
              !base.construction_unknown || base.made_by_metaclass
            }),
          checks_instances: def.has_unknown_bases || base_checks_instances,
          patches: 0,
          test_case: test_case.then_some((self.current, def.name_span)),
          skipped: false,
          unknown_base,
          impure_writes: Vec::new(),
          attrs_given_up: 0,
        };
        match self.classes.get_mut(id) {
          // The same statement run again in the same run: what happened to the class since
          // still happened to it.
          Some(existing) => {
            let existing = std::mem::replace(existing, made);
            let info = &mut self.classes[id];
            info.patches = existing.patches;
            info.replaced = existing.replaced;
            info.handed_on = existing.handed_on;
            info.changed_in_project = existing.changed_in_project;
            info.set_by_name = existing.set_by_name;
            info.volatile = existing.volatile;
            info.written_in_bodies = existing.written_in_bodies;
            info.skipped = existing.skipped;
            info.why = existing.why;
            info.attr_why = existing.attr_why;
            info.impure_writes = existing.impure_writes;
          }
          None => self.classes.push(made),
        }

        self.scope.push(Frame::class(&def.locals));
        self.qualname.push(def.name.clone());
        self.class_stack.push(id);
        let body_flow = self.infer_block(&def.body);
        self.make_dataclass(id, def);
        self.class_stack.pop();
        self.qualname.pop();
        let body = self.scope.pop();
        let maybe_unbound = body.maybe_unbound();
        let attrs = body.vars;
        // A metaclass given the Python 2 way, or a hook for what counts as a subclass.
        if attrs.contains_key("__metaclass__") || attrs.contains_key("__subclasshook__") {
          self.classes[id].checks_instances = true;
        }
        if let Some(Ty::Class { id: metaclass, .. }) = attrs.get("__metaclass__") {
          self.classes[id].metaclass = Some(*metaclass);
        }
        self.classes[id].attrs = attrs
          .into_iter()
          .map(|(name, ty)| {
            // Bound on some of the paths through the body only (8.8, 4.2.1): on the others the
            // class does not have it. Not said of a special method, which what the language
            // calls implicitly is taken to find.
            let ty = match maybe_unbound.contains(&name) && !is_dunder(&name) {
              true => Ty::union([ty, Ty::Absent]),
              false => ty,
            };
            (name.to_string(), ty)
          })
          .collect();
        // The body raised: so does the statement, which makes no class (8.8).
        if body_flow == Flow::Exit {
          return Flow::Exit;
        }
        if let Some(Ty::Function { id: finalizer, .. }) = self.classes[id].attrs.get("__del__") {
          self.finalizers.push(*finalizer);
        }
        // A metaclass of the project makes the class: followed, what it gives the class is
        // known, and the class is no longer one whose making is not. So too where the only
        // base from outside the project is `unittest.TestCase`, which is handed to it as is.
        let plainly = (!def.has_unknown_bases || def.metaclass_only)
          && written.iter().zip(&base_values).all(|(base, value)| match value {
            Ty::Class { id, .. } => {
              let base = &self.classes[*id];
              !base.outside || base.plainly_outside
            }
            Ty::Stub(stub) => self.library_base(&stub.name) == Some(library::Base::TestCase),
            _ => self.names_builtin(*base, "object"),
          });
        let written = (foreign_base && plainly).then(|| {
          let object = self
            .stdlib
            .class_named("builtins", "object")
            .map(|item| self.stdlib.value(item));
          def
            .bases
            .iter()
            .zip(&base_values)
            .map(|(base, value)| match &object {
              Some(object) if self.names_builtin(*base, "object") => object.clone(),
              _ => value.clone(),
            })
            .collect()
        });
        let made = match !foreign_base && bases.iter().all(|base| !self.classes[*base].outside)
          || plainly
        {
          true => self.make_class(id, &def.name, def.name_span, &bases, written, None, true),
          false => metaclass::Made::NotCalled,
        };
        // The metaclass raised: so does the statement, which binds nothing (8.8).
        if made == metaclass::Made::Raised {
          self.raise_here();
          return Flow::Exit;
        }
        let followed = made == metaclass::Made::Made;
        // A descriptor is told which class it is in and under what name, and may do anything
        // with that: `__set_name__` runs here, without being followed.
        let hooks: Vec<Ty> = self.classes[id]
          .attrs
          .values()
          .filter_map(|ty| ty.instance_class())
          .filter_map(|class| self.class_attribute(class, "__set_name__").cloned())
          .collect();
        for hook in hooks {
          self.classes[id].opaque = true;
          self.classes[id].changed_in_project = true;
          self.classes[id].replaced = true;
          crate::heap::giving_up_for("an attribute's `__set_name__` ran on it, which is not followed", || {
            self.note_class_given_up(id)
          });
          if let Ty::Function { id: hook, .. } = hook {
            self.run_unseen(hook);
          }
        }
        // Hooks the class defines or inherits that change what attribute access and
        // construction do. A base handed to code that is not followed is taken as written:
        // that code rarely gives it hooks, and a subclass made after it is no different from
        // one made before.
        let defines =
          |this: &Self, hook: &str| this.class_attribute_through(id, hook, true).is_some();
        let reads_hooked = defines(self, "__getattribute__");
        // A `__setattr__` or `__delattr__` of the project's is followed where an attribute is
        // assigned or deleted; only one that is not makes writes unknown.
        let unfollowed = |this: &Self, hook: &str| {
          matches!(this.class_attribute_through(id, hook, true), Some(found) if !matches!(found, Ty::Function { .. }))
        };
        let writes_hooked = unfollowed(self, "__setattr__") || unfollowed(self, "__delattr__");
        // `__init_subclass__` of a base runs for this class and may give it anything.
        let subclass_hook = self.classes[id].mro[1..]
          .iter()
          .any(|base| self.classes[*base].attrs.contains_key("__init_subclass__"));
        let hooks: Vec<usize> = self.classes[id].mro[1..]
          .iter()
          .filter_map(
            |base| match self.classes[*base].attrs.get("__init_subclass__") {
              Some(Ty::Function { id, .. }) => Some(*id),
              _ => None,
            },
          )
          .collect();
        for hook in hooks {
          self.run_unseen(hook);
        }
        let info = &mut self.classes[id];
        info.reads_hooked = reads_hooked;
        info.writes_hooked = writes_hooked;
        info.opaque |= reads_hooked || subclass_hook;
        if defines(self, "__getattr__") {
          self.classes[id].getattr_hooked = true;
        }
        if defines(self, "__new__") {
          self.classes[id].construction_unknown = true;
          self.classes[id].made_by_metaclass = false;
        }
        if followed {
          let opaque =
            outside_base || unordered || bases.iter().any(|base| self.classes[*base].opaque);
          self.made_class(id, opaque, base_checks_instances);
        } else {
          // A base that may be one of several classes of the project has the metaclass of the
          // one it is (3.3.3.3): each such metaclass may be the one called, and so may the one
          // the other bases give, rather than one of those derived from it.
          let mut metaclasses: Vec<usize> = base_values
            .iter()
            .filter_map(|value| match value {
              Ty::Union(members) => Some(members),
              _ => None,
            })
            .flatten()
            .filter_map(|member| match member {
              Ty::Class { id: base, .. } => self.classes[*base].metaclass,
              _ => None,
            })
            .filter(|metaclass| Some(*metaclass) != self.classes[id].metaclass)
            .collect();
          metaclasses.sort_unstable();
          metaclasses.dedup();
          let certain = metaclasses.is_empty();
          if !certain && made == metaclass::Made::NotCalled {
            metaclasses.extend(self.classes[id].metaclass);
          }
          let called = made != metaclass::Made::NotCalled || !certain;
          self.unmade_class(id, first_base, def.bases.len(), called, None, def.name_span);
          for metaclass in metaclasses {
            self.on_some_paths(|this| this.metaclass_called_for_unknown(metaclass, id, None, def.name_span));
          }
        }
        let name = def.name.clone();
        self.bind_decorated(
          &def.name,
          Ty::Class {
            id,
            name: name.into(),
          },
          decorators,
          None,
        );
      }
      Stmt::Return { value } => {
        let ty = value.map_or(Ty::None, |value| self.infer_expr(value));
        // Working it out raised: nothing is returned on this path.
        if self.stopped.is_some() || self.caught.is_some() {
          return Flow::Exit;
        }
        // On the way out, after the value is worked out.
        self.run_pending(0);
        self.record_return(ty);
        self.abandon();
        return Flow::Exit;
      }
      Stmt::Raise { value } => {
        if let Some(value) = value {
          self.infer_expr(*value);
        }
        // Working out what to raise raised something else.
        if self.stopped.is_some() {
          return Flow::Exit;
        }
        if self.raised.is_some() {
          let kind = match value {
            Some(value) => {
              let class = match &self.module.exprs[*value] {
                Expr::Call { callee, .. } => *callee,
                _ => *value,
              };
              if self.names_builtin(class, "AttributeError") {
                Raised::AttributeError
              } else if NOT_ATTRIBUTE_ERRORS
                .iter()
                .any(|name| self.names_builtin(class, name))
              {
                Raised::Other
              } else {
                Raised::Maybe
              }
            }
            None => Raised::Maybe,
          };
          if let Some(raised) = &mut self.raised {
            raised.push(kind);
          }
        }
        self.raise_here();
        return Flow::Exit;
      }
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
      Stmt::Break | Stmt::Continue => {
        if let Some(outside) = self.loop_pending.last() {
          self.run_pending(*outside);
        }
        if let Some(exits) = self.loop_exits.last_mut() {
          exits.push((self.scope.clone(), matches!(stmt, Stmt::Break)));
        }
        self.abandon();
        return Flow::Exit;
      }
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
      Stmt::Delete(targets) => {
        for target in targets {
          match target {
            // Unbound, as it has to be first: `del` of a variable not bound raises.
            DeleteTarget::Name(id) => {
              if let Expr::Name(name) = &self.module.exprs[*id] {
                self.check_bound(name, *id, "deleted");
                self.scope.unbind(name);
              }
            }
            DeleteTarget::Attribute(object, attr) => {
              let object_ty = self.infer_expr(*object);
              self.delete_attribute(*object, &object_ty, attr);
            }
            DeleteTarget::Item(object, index) => {
              let object_ty = self.infer_expr(*object);
              let index_ty = self.infer_expr(*index);
              self.require_dunder(*object, "__delitem__");
              let at = self.module.span(*object).cover(self.module.span(*index));
              self.note_size_change(*object, &object_ty, "__delitem__", std::slice::from_ref(&index_ty), &[*index], at);
              self.delete_item(*object, &object_ty, index_ty);
            }
            DeleteTarget::Slice {
              object,
              start,
              stop,
              step,
            } => {
              let object_ty = self.infer_expr(*object);
              self.require_dunder(*object, "__delitem__");
              self.delete_slice(*object, *object, &object_ty, [*start, *stop, *step]);
            }
          }
        }
      }
      Stmt::Expr(expr) => {
        // A call that never returns: one of the project's that raises on every path, or
        // one the standard library declares `NoReturn` (`sys.exit()`).
        self.coroutine_made = None;
        let ty = self.infer_expr(*expr);
        self.note_dropped(*expr, &ty);
        if self.stopped.is_some() {
          return Flow::Exit;
        }
        if ty == Ty::Never {
          self.raise_here();
          return Flow::Exit;
        }
        self.unfollowed_call =
          ty == Ty::External && matches!(self.module.exprs[*expr], Expr::Call { .. });
      }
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
    if self.stopped.is_some() || self.caught.is_some() {
      return;
    }
    // Come to by way of something not proven: what is found with it later is not either.
    let ty = match self.relied_on_unseen.get() {
      Some(_) => {
        self.held_unseen.set(true);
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
        if self.stopped.is_some() || self.caught.is_some() {
          return;
        }
        self.require_dunder(*object, "__setitem__");
        if self.is_sys_modules(*object) {
          self.module_put_in_sys(Some(*index), Some(&index_ty));
        }
        let at = self.module.span(*object).cover(self.module.span(*index));
        self.note_size_change(*object, &object_ty, "__setitem__", std::slice::from_ref(&index_ty), &[*index], at);
        self.assign_item(*object, &object_ty, index_ty, ty);
      }
      AssignTarget::Tuple(names) => {
        // Unpacking an object goes through it, which runs its `__iter__` or `__getitem__`.
        if self.load(&ty).instance_class().is_some() {
          self.call_dunder(&ty, "__iter__", Vec::new());
          if self.stopped.is_some() {
            return;
          }
          self.used_unseen(&ty);
        }
        for (name, ty) in names.iter().zip(self.unpacked_to(&ty, names.len())) {
          self.bind(name, ty);
        }
      }
    }
  }

  /// Infers a function body in a fresh frame, returning what its paths did and the state of its
  /// frame on return (joined over every `return`).
  fn infer_body(&mut self, def: &'m FunctionDef, ctx: FnCtx, mut frame: Frame) -> (FnCtx, Frame) {
    let activation = self.activation_for(def);
    frame.activation = activation;
    self.fn_stack.push(ctx);
    // What the body gives up on was reached through the expression that runs it.
    let sites = crate::heap::enter_call_site();
    self.scope.push(frame);
    // Loops of the caller are not ours to `break` out of, nor are its `finally` blocks run by
    // a `return` here.
    let loop_exits = std::mem::take(&mut self.loop_exits);
    let loop_pending = std::mem::take(&mut self.loop_pending);
    let pending = std::mem::take(&mut self.pending);
    let finally_entries = std::mem::take(&mut self.finally_entries);
    let abandoned = std::mem::take(&mut self.abandoned);
    if self.infer_block(&def.body) == Flow::Next {
      // Falling off the end returns `None`.
      self.record_return(Ty::None);
    }
    self.loop_exits = loop_exits;
    self.loop_pending = loop_pending;
    self.pending = pending;
    self.finally_entries = finally_entries;
    self.abandoned = abandoned;
    let mut ctx = self.fn_stack.pop().unwrap();
    crate::heap::leave_call_site(sites);
    // What the call leaves behind is what its returning paths did, joined. No path returns
    // only when every path raises.
    if let Some(exit) = ctx.exit_state.take() {
      self.scope = exit;
    }
    // What it returns may be a different object on each path.
    if let Some(ret) = &mut ctx.ret {
      self.scope.heap.compact(ret);
    }
    let frame = self.scope.pop();
    // This run is over; the functions it defined keep the frames they closed over, and share
    // them, so what one changes the others see.
    if !ctx.defined.is_empty() && self.may_reach_defined(activation, &ctx) {
      let rebound: Vec<String> = ctx
        .defined
        .iter()
        .flat_map(|&id| self.def(id).rebinds.iter().cloned())
        .collect();
      self.scope.close_over(activation, frame.clone(), &rebound);
    }
    (ctx, frame)
  }

  /// What `__name__` holds in the module whose code runs now: what a class made now gets as
  /// its `__module__`.
  pub(super) fn dunder_name_here(&self) -> Ty {
    self
      .scope
      .module_variable(self.current, "__name__")
      .cloned()
      .unwrap_or(Ty::Str(None))
  }

  /// The activation for a run of `def` starting now: a new one, unless a pass through a loop
  /// started the same run before; see [`TyCheck::pass_activations`].
  fn activation_for(&mut self, def: &FunctionDef) -> u32 {
    let activation = self.new_activation(def);
    self
      .activation_writes
      .entry(activation)
      .or_insert_with(crate::heap::next_write);
    if !self.checked_marks.is_empty() {
      self.checked_activations.push(activation);
    }
    activation
  }

  /// See [`TyCheck::activation_for`].
  fn new_activation(&mut self, def: &FunctionDef) -> u32 {
    let site = std::ptr::from_ref(def) as usize;
    let Some(runs) = self.loop_runs.last_mut() else {
      self.next_activation += 1;
      return self.next_activation - 1;
    };
    let count = runs.started.entry(site).or_insert(0);
    let key = (runs.loop_id, runs.owner, site, *count);
    *count += 1;
    let next = &mut self.next_activation;
    *self.pass_activations.entry(key).or_insert_with(|| {
      *next += 1;
      *next - 1
    })
  }

  /// Whether anything may still reach a function the run with this activation defined, now
  /// that it is over: only then is its frame kept for them. One reached by nothing can never
  /// be called; keeping its frame would only make each run differ from the last, so that a
  /// loop calling the function would never settle.
  fn may_reach_defined(&self, activation: u32, ctx: &FnCtx) -> bool {
    // Handed to code that is not followed, or held by a class it defined.
    if ctx.defined.iter().any(|&id| {
      let info = &self.functions[id];
      info.released || info.class.is_some()
    }) || self.scope.has_closed_within(activation)
    {
      return true;
    }
    // Where they are most often found first, and the store last: it is the most to go through.
    let defined = |id: crate::ty::FuncId| ctx.defined.contains(&id);
    if ctx.ret.as_ref().is_some_and(|ret| ret.any_function(&defined))
      || ctx.yields.as_ref().is_some_and(|yields| yields.any_function(&defined))
      || self.scope.holds_function(&defined)
      || self.classes_hold_any(&ctx.defined)
    {
      return true;
    }
    // And what classes were given on this path under names not known, which only the class
    // holds.
    if self.given_by_name_seen.iter().any(|class| {
      self
        .scope
        .class_attr(*class, GIVEN_BY_NAME)
        .is_some_and(|given| given.any_function(&defined))
    }) {
      return true;
    }
    // In the store, only what was written since the run first started may hold them: the
    // functions did not exist before.
    let since = self.activation_writes.get(&activation).copied().unwrap_or(0);
    self.scope.heap.holds_function_since(since, &defined)
  }

  /// Whether the attributes of any class hold one of functions `ids`.
  fn classes_hold_any(&self, ids: &[usize]) -> bool {
    let mut held = self.held_by_classes.borrow_mut();
    held.update(self.classes.iter().map(|class| &class.attrs));
    let holds = ids.iter().any(|id| held.holds(*id));
    debug_assert_eq!(
      holds,
      self.classes.iter().any(|class| {
        class
          .attrs
          .values()
          .any(|ty| ty.any_function(&|id| ids.contains(&id)))
      }),
      "what is kept of the functions classes hold is what they hold"
    );
    holds
  }

  /// Evaluates the default values of `params`, from left to right, as a `def` does when it runs
  /// (8.7): what each gives, by position. The function keeps them (see
  /// [`TyCheck::keep_defaults`]).
  fn evaluate_defaults(&mut self, params: &'m [hir::Param]) -> Vec<Option<Ty>> {
    params
      .iter()
      .map(|param| {
        let default = param.default?;
        Some(self.infer_expr(default))
      })
      .collect()
  }

  /// What function `function` (or the one a method bound to it holds) keeps as its defaults is
  /// read as `__defaults__` or `__kwdefaults__`, a tuple or dict not followed: what they hold
  /// is held there.
  pub(super) fn defaults_read(&mut self, function: &Ty) {
    let mut functions = Vec::new();
    self.load(function).functions(&mut functions);
    for id in functions {
      let defaults: Vec<Ty> = self.functions[id].defaults.iter().flatten().cloned().collect();
      for value in &defaults {
        self.forget_held(value);
      }
    }
  }

  /// Keeps `defaults`, what the `def` of `function` gave its parameters when it ran, for the
  /// calls that do not pass them: joined with what earlier runs gave, objects of the store
  /// among them, which the function holds, and which are given up with it when it is handed to
  /// code not followed (see [`TyCheck::release_function`]). Nothing is kept while a definition
  /// is checked, which runs nothing; nor for what is not a function of the project's: there,
  /// what they hold is held where it is not followed.
  fn keep_defaults(&mut self, function: &Ty, defaults: Vec<Option<Ty>>) {
    let Ty::Function { id, .. } = function else {
      for value in defaults.iter().flatten() {
        self.forget_held(value);
      }
      return;
    };
    if self.scope.is_forgetting() {
      for value in defaults.iter().flatten() {
        self.forget_held(value);
      }
      return;
    }
    let released = self.functions[*id].released;
    if released {
      for value in defaults.iter().flatten() {
        self.escape(value);
      }
    }
    let kept = &mut self.functions[*id].defaults;
    if kept.len() < defaults.len() {
      kept.resize(defaults.len(), None);
    }
    for (index, value) in defaults.into_iter().enumerate() {
      let Some(value) = value else {
        continue;
      };
      kept[index] = Some(match kept[index].take() {
        Some(earlier) => earlier.join(&value),
        None => value,
      });
    }
  }

  /// Infers a definition on its own: parameters start unconstrained and pick up duck constraints
  /// from how the body uses them.
  fn infer_function_def(&mut self, def: &'m FunctionDef) -> Ty {
    // A call in an annotation is made here, unless annotations are kept as text: either way
    // it may have been.
    for callee in &def.annotation_callees {
      let called = self.infer_expr(*callee);
      self.escape_expr(*callee, &called);
    }
    // A function defined here can set attributes on the parameters it closes over.
    for name in &def.free_names {
      self.note_mutated(name);
    }
    let home = self.scope.home_activation();
    let site = (std::ptr::from_ref(def) as usize, home);
    let id = *self.defined_ids.entry(site).or_insert(self.functions.len());
    let info = FuncInfo {
      def,
      module: self.current,
      home_is_module: (home as usize) < self.modules.len(),
      home,
      effects: Vec::new(),
      released: false,
      mutates: Vec::new(),
      active: 0,
      class: self
        .class_stack
        .last()
        .copied()
        .filter(|_| self.scope.in_class_body()),
      relied_on: Vec::new(),
      altered: false,
      renamed: false,
      defaults: Vec::new(),
      attrs_lost: false,
      cached: false,
      cached_results: Vec::new(),
      made_once: self.fn_stack.len() == 1 && self.scope.at_module_level() && self.loop_exits.is_empty(),
      awaited_ret: None,
      relied_on_functions: Vec::new(),
      replaced: false,
      stub_constrained: HashSet::default(),
      gone_through: HashSet::default(),
      gone_again: HashSet::default(),
      read_by_name: Vec::new(),
      class_writes: Vec::new(),
      name_writes: Vec::new(),
    };
    match self.functions.get_mut(id) {
      // The same definition evaluated again in the same run, in a loop: what happened to the
      // function since still happened to it.
      Some(existing) => {
        *existing = FuncInfo {
          released: existing.released,
          active: existing.active,
          altered: existing.altered,
          renamed: existing.renamed,
          made_once: existing.made_once,
          defaults: existing.defaults.clone(),
          attrs_lost: existing.attrs_lost,
          cached: existing.cached,
          cached_results: existing.cached_results.clone(),
          replaced: existing.replaced,
          ..info
        };
      }
      None => self.functions.push(info),
    }
    let consulted_before = self.consulted.borrow().len();
    let functions_before = self.consulted_functions.borrow().len();
    if let Some(enclosing) = self.fn_stack.last_mut()
      && !enclosing.defined.contains(&id)
    {
      enclosing.defined.push(id);
    }

    let ctx = FnCtx {
      func: Some(id),
      params: def.params.iter().map(|param| param.name.clone()).collect(),
      ..FnCtx::default()
    };
    let mut frame = Frame::for_definition(def.params.iter().map(|param| param.name.as_str()));
    // `*args` and `**kwargs` are local names too; what they hold is up to the caller.
    for name in def.vararg.iter().chain(&def.kwarg) {
      frame.vars.insert(name.as_str().into(), Ty::External);
    }
    // The body does not run now. Infer it against a copy of the state, so nothing it does is
    // taken to have happened, and without the current values of the variables around it, which
    // may differ by the time it is called.
    let outer = self.scope.clone();
    { let kept = self.unchanged_here(); self.scope.forget_values(&self.rebound_here(), &kept, &self.steady_names[self.current]); }
    self.bind_tables_bound_later();
    self.scope.handling_floor = self.handling;
    // Nor are the classes and functions of the program changed by it.
    self.undo_marks.push(self.undo_log.len());
    self.checked_marks.push(self.checked_activations.len());
    // When the body runs, the function's own name holds the function, unless a decorator puts
    // something else in its place or the name is bound again: a call of itself in its body
    // calls it.
    if !def.is_decorated && !self.rebound_here().contains(&def.name) {
      let itself = Ty::Function {
        id,
        params: def
          .params
          .iter()
          .map(|param| (param.name.clone(), Ty::External))
          .collect(),
        ret: Ty::External.into(),
        dict: None,
      };
      self.scope.define(&def.name, itself);
    }
    self.fresh_star_params(def, &mut frame);
    let before = self.scope.clone();
    let wrote_unknown = crate::heap::wrote_unknown_mark();
    let lost_before = self.lost_track;
    // Once for each definition, not for one met in a call or in a pass that will be repeated; and
    // for one inside another that is gone through as it is declared, only then.
    let once = self.call_depth == 0 && self.quiet == 0 && self.speculating == 0;
    let declared = match once && !self.declared_later && !def.is_declaration && def.name != hir::LAMBDA {
      true => self.declared_params(def),
      false => Vec::new(),
    };
    let declared_later = self.declared_later;
    self.declared_later |= !declared.is_empty();
    let (mut ctx, gave_up) = self.run_definition(def, id, ctx, frame);
    self.declared_later = declared_later;
    let mut effects = self.scope.changed_names(&before);
    // A loop in the body that did not settle forgot every variable: not that the body
    // binds them. It can bind only what it declares `global` or `nonlocal` (what the functions
    // it calls bind is theirs, applied when they are run).
    if self.lost_track != lost_before {
      effects.retain(|name| def.rebinds.contains(name));
    }
    self.functions[id].effects = effects;
    self.functions[id].stub_constrained = ctx.stub_constrained.clone();
    self.functions[id].gone_through = ctx.gone_through.clone();
    self.functions[id].gone_again = ctx.gone_again.clone();
    self.functions[id].read_by_name = ctx.read_by_name.clone();
    // A parameter declared to take any iterable, an iterator included, that the body goes
    // through more than once.
    if once {
      for param in &def.params {
        if ctx.gone_again.contains(&param.name)
          && param.annotation.as_ref().is_some_and(takes_any_iterable)
        {
          let message = format!(
            "`{}` is declared to take any iterable, an iterator included, but the body goes through it more than once: an iterator would give nothing the second time",
            param.name
          );
          self.report(Diagnostic::new(Rule::IteratedTwice, message, param.span));
        }
      }
    }
    self.functions[id].mutates = def
      .params
      .iter()
      .map(|param| ctx.mutated.contains(&param.name))
      .collect();
    // What the body returns against what the function is declared to return.
    let has_body = !def.is_deferred && !def.is_declaration && !ctx.saw_unsupported;
    if let (Some(annotation), Some(ret), true) = (&def.returns, &ctx.ret, has_body) {
      let declared = self.resolve(self.current, annotation);
      // Without a `return` anywhere, it is `None` only if the end of the body is reached,
      // which it is not when the last thing it does is call something that raises.
      let falls_off = !def.has_return && *ret == Ty::None;
      if !falls_off && self.fits_nowhere(ret, &declared) {
        let message = format!(
          "`{}` returns `{}`, but is declared to return `{annotation}`",
          def.name,
          self.show(ret)
        );
        self.report(Diagnostic::new(
          Rule::Annotation,
          message,
          def.name_span,
        ));
      }
    }
    let mut relied_on: Vec<(usize, u32)> = self.consulted.borrow()[consulted_before..]
      .iter()
      .map(|class| (*class, self.classes[*class].patches))
      .collect();
    relied_on.sort_unstable();
    relied_on.dedup();
    self.functions[id].relied_on = relied_on;
    let mut relied_on_functions = self.consulted_functions.borrow()[functions_before..].to_vec();
    relied_on_functions.sort_unstable();
    relied_on_functions.dedup();
    self.functions[id].relied_on_functions = relied_on_functions;
    // What it returns and requires outlives the state the body was inferred in.
    if let Some(ret) = &mut ctx.ret {
      *ret = self.scope.heap.detach(ret);
    }
    if let Some(constraints) = &mut ctx.constraints {
      for constraint in constraints {
        *constraint = self.scope.heap.detach(constraint);
      }
    }
    self.scope = outer;
    // Nor did it write into anything: a module is not run again for what a body it defines
    // would write (see `TyCheck::knows_more_than_its_run`).
    crate::heap::forget_wrote_unknown_since(wrote_unknown);
    self.undo_definition();
    if once && !declared_later && !gave_up && !def.is_declaration && def.name != hir::LAMBDA {
      // Written at module level or in a class there, it is gone through once every module has
      // run: what its annotations name is there by then, and so is all its class is given, by the
      // classes that inherit from it too.
      if self.fn_stack.len() > 1 {
        if !declared.is_empty() {
          self.check_as_declared(def, id, declared);
        }
      } else if !self.to_check_as_declared.iter().any(|waiting| waiting.id == id) {
        self.to_check_as_declared.push(ToCheckAsDeclared {
          def,
          id,
          qualname: self.qualname.clone(),
        });
      }
    }
    if gave_up {
      // Too much work to finish: nothing is claimed about what it requires or returns.
      ctx.constraints = None;
      ctx.ret = None;
    }

    let mut constraints = ctx.constraints.clone().unwrap_or_default().into_iter();
    let params: Vec<(String, Ty)> = def
      .params
      .iter()
      .map(|param| {
        let constraint = constraints.next().unwrap_or(Ty::External);
        (param.name.clone(), constraint)
      })
      .collect();
    // Calling a generator or coroutine function does not give what its body returns: a
    // generator gives what the body yields, one at a time.
    // What calling a coroutine function gives is made where it is called (see
    // `TyCheck::make_coroutine`).
    if def.is_coroutine {
      self.functions[id].awaited_ret = (!ctx.saw_unsupported).then(|| ctx.return_ty());
    }
    let ret = match &ctx.yields {
      Some(yields) if def.is_generator && !ctx.saw_unsupported => {
        Ty::Iterator(Box::new(self.scope.heap.detach(yields)))
      }
      _ if def.is_deferred && !def.is_coroutine && !def.is_generator => {
        self.stub_object("types", "AsyncGeneratorType")
      }
      _ if def.is_deferred => Ty::External,
      _ => ctx.return_ty(),
    };

    // Record the definition-site view only: not re-evaluations for a call, nor passes that
    // will be repeated, nor the pass with parameters taken as declared (see
    // `TyCheck::check_as_declared`), whose view rests on the annotations.
    if self.call_depth == 0
      && self.quiet == 0
      && self.speculating == 0
      && !self.as_declared
      && def.name != hir::LAMBDA
    {
      let mut name = self.qualname.join(".");
      if !name.is_empty() {
        name.push('.');
      }
      name.push_str(&def.name);
      let signature = Signature {
        name,
        span: def.name_span,
        params: def
          .params
          .iter()
          .zip(&params)
          .map(|(param, (_, constraint))| SignatureParam {
            name: param.name.clone(),
            constraint: constraint.clone(),
            annotation: param.annotation.as_ref().map(ToString::to_string),
            has_default: param.has_default,
            keyword_only: param.kind == ParamKind::KeywordOnly,
          })
          .collect(),
        vararg: def.vararg.clone(),
        kwarg: def.kwarg.clone(),
        ret: ret.clone(),
        returns: def.returns.as_ref().map(ToString::to_string),
      };
      // A definition reached on several paths (e.g. after a branch that returns) is one
      // function; keep its latest signature.
      let signatures = &mut self.signatures[self.current];
      match signatures.iter_mut().find(|s| s.span == def.name_span) {
        Some(existing) => *existing = signature,
        None => signatures.push(signature),
      }
    }

    // Each run of the `def` makes a function of its own, with an empty `__dict__`. Only the
    // function holds it, and what reads it through `__dict__` or `vars()`: no other dict may be
    // it, so it is not among the dicts found by kind.
    let dict = match self.scope.heap.alloc_private(Ty::dict_of(ty::Entries::default())) {
      Ty::Ref(dict) => Some(ObjectRef {
        kind: ObjectKind::FunctionDict,
        id: dict.id,
      }),
      _ => None,
    };
    let made = Ty::Function {
      id,
      params: params.into(),
      ret: ret.into(),
      dict,
    };
    self.function_values.insert(id, made.clone());
    made
  }

  /// Goes through the body of function `id`, defined by `def`, apart from any call of it, in
  /// `frame`, from the state there is: what its paths did, and whether its budget ran out.
  fn run_definition(&mut self, def: &'m FunctionDef, id: usize, ctx: FnCtx, frame: Frame) -> (FnCtx, bool) {
    self.qualname.push(format!("{}.<locals>", def.name));
    let held_unseen = self.held_unseen.replace(false);
    // A definition met while evaluating a call is part of that call's work.
    let shared = self.call_depth > 0;
    // A definition is not a call: nothing in its body is reached by defining it, and what
    // fails in it is not caught by a `try` around the definition.
    self.conditional += 1;
    let catching = std::mem::take(&mut self.catching);
    let caught = self.caught.take();
    // The body is not on the path the definition is written on.
    let speculative = std::mem::take(&mut self.speculative);
    // Defined while a call is followed: what fails in its body is the definition's, checked
    // where it is written, not the call's.
    let quiet = u32::from(shared);
    self.quiet += quiet;
    // Each definition has its own allowance, but a file full of functions that each use
    // all of theirs (calling down through layers of others) would take the product. Once
    // the file's definitions have used a share of work together, the rest get little.
    // In a run made only to find what a module's import changes (see
    // `TyCheck::run_modules_not_run`), nothing found in a body is reported, and the body is
    // checked again where the module runs for real: each gets what is left once the share is
    // used.
    let spent = match self.as_declared {
      true => self.declared_work,
      false => self.definition_work,
    };
    let allowance = if spent < FILE_DEFINITION_BUDGET && self.speculating == 0 {
      DEFINITION_BUDGET
    } else {
      SPENT_DEFINITION_BUDGET
    };
    let work_before = self.work;
    // A method of a test class runs only when unittest runs it, which the checker follows once
    // the module is imported (`unittest.rs`), keeping the rest of the project as if it had not:
    // what its body would do to the project's classes and functions is not done by defining it.
    let marks = self.runs_after_import(id).then(|| self.test_marks());
    let apart = crate::heap::hold_apart();
    let ((ctx, _), gave_up) =
      self.with_budget(allowance, shared, |this| this.infer_body(def, ctx, frame));
    crate::heap::hold_again(apart);
    if let Some(marks) = marks {
      self.put_back_marks(marks);
    }
    if !shared {
      match self.as_declared {
        true => self.declared_work += self.work - work_before,
        false => self.definition_work += self.work - work_before,
      }
    }
    self.conditional -= 1;
    self.quiet -= quiet;
    self.catching = catching;
    self.caught = caught;
    self.speculative = speculative;
    self.qualname.pop();
    self.held_unseen.set(held_unseen);
    (ctx, gave_up)
  }

  /// What `annotation`, that of `param`, a parameter of a function of `module`, declares. With
  /// `None` as its default (`x: T = None`) it may be `None` too, as PEP 484 first had it.
  pub(super) fn resolve_param(&self, module: usize, param: &hir::Param, annotation: &Annotation) -> Ty {
    let declared = self.resolve(module, annotation);
    let exprs = &self.modules[module].exprs;
    match param.default {
      Some(default) if matches!(exprs[default], Expr::None) && declared != Ty::External => {
        Ty::union([declared, Ty::None])
      }
      _ => declared,
    }
  }

  /// The parameters of `def` whose annotations say what they are, with what that is.
  fn declared_params(&self, def: &'m FunctionDef) -> Vec<(&'m str, Ty)> {
    let declared = def.params.iter().filter_map(|param| {
      let ty = self.resolve_param(self.current, param, param.annotation.as_ref()?);
      Some((param.name.as_str(), usable(ty)?))
    });
    declared.collect()
  }

  /// Notes the methods each class has, for [`TyCheck::attributes_given`]: once every class is
  /// known.
  pub(super) fn note_methods(&mut self) {
    let mut methods_of: HashMap<usize, Vec<usize>> = HashMap::default();
    for (id, info) in self.functions.iter().enumerate() {
      if let Some(class) = info.class {
        methods_of.entry(class).or_default().push(id);
      }
    }
    self.methods_of = Some(methods_of);
    let methods = self.functions.iter().filter_map(|info| Some((info, self.classes[info.class?].name.as_str())));
    let stored = methods.flat_map(|(info, class)| {
      let stores = info.def.on_first.stores.iter();
      stores.map(move |attr| mangled(class, attr).into_owned())
    });
    self.set_on_first = stored.collect();
  }

  /// Goes through a function as it is declared, if its parameters are annotated, or it is a method
  /// that reads an attribute its class is declared to have. In a method, the first parameter is
  /// an object of the class.
  /// Whether it was gone through only to explain what it reveals (`--why`): a method that reads
  /// nothing of its object known to be declared, where what it finds is otherwise not looked for.
  pub(super) fn check_function_as_declared(&mut self, function: ToCheckAsDeclared<'m>) -> bool {
    let ToCheckAsDeclared { def, id, qualname } = function;
    let mut declared = self.declared_params(def);
    let mut only_to_explain = false;
    if let Some((class, object)) = self.declared_self(def, id) {
      let attributes = self.attributes_declared(class);
      let reads = def.on_first.reads.iter();
      let name = self.classes[class].name.as_str();
      let mut reads = reads.map(|(read, _)| mangled(name, read));
      // What an undecorated method calls on its object is checked as it is (see
      // `TyCheck::check_self_calls`).
      // What its own methods and properties say they return is known only so.
      let calls = |read: &str| match self.class_attribute(class, read) {
        Some(found) => def.is_decorated || self.declares_returned(found),
        None => false,
      };
      // An object a class method makes of its class (3.2, "Class method objects") is one of the
      // class, or of a subclass: what is called on it is checked as declared.
      let makes = def.on_first.makes && self.body_given(def, self.functions[id].module) == Some(call::BodyGiven::Class);
      if !declared.is_empty()
        || makes
        || reads.any(|read| attributes.iter().any(|(attr, _)| *attr == *read) || calls(&read))
      {
        declared.push((def.params[0].name.as_str(), object));
      } else if crate::heap::explaining() {
        only_to_explain = true;
        declared.push((def.params[0].name.as_str(), object));
      }
    }
    if !declared.is_empty() {
      let outer = std::mem::replace(&mut self.qualname, qualname);
      self.check_as_declared(def, id, declared);
      self.qualname = outer;
    }
    only_to_explain
  }

  /// Whether `found`, which a class has under some name, is a function, or a descriptor of one, that
  /// declares it returns something.
  fn declares_returned(&self, found: &Ty) -> bool {
    match found {
      Ty::Descriptor(_, function) => self.declares_returned(function),
      Ty::Function { id, .. } => {
        let returns = &self.def(*id).returns;
        returns.as_ref().is_some_and(|returns| returns.to_string() != "None")
      }
      _ => false,
    }
  }

  /// What the first parameter of function `id`, defined by `def`, holds where it is a method: an
  /// object of its class, or the class. `None` for any other function, for one whose decorators do
  /// not say unless it names the parameter `self`, and where the parameter is annotated.
  fn declared_self(&self, def: &FunctionDef, id: usize) -> Option<(usize, Ty)> {
    let class = self.functions[id].class?;
    let first = def.params.first()?;
    let info = &self.classes[class];
    if first.annotation.is_some() || first.kind == ParamKind::KeywordOnly || info.metatype {
      return None;
    }
    let itself = Ty::Class {
      id: class,
      name: info.name.clone().into(),
    };
    let given = match self.body_given(def, self.functions[id].module) {
      _ if IMPLICIT_CLASS_METHODS.contains(&def.name.as_str()) => call::BodyGiven::Class,
      None if first.name == "self" => call::BodyGiven::Object,
      given => given?,
    };
    match given {
      call::BodyGiven::Object => Some((class, self.object_declared_of(&itself))),
      call::BodyGiven::Class => Some((class, itself)),
      call::BodyGiven::Nothing => None,
    }
  }

  /// What objects of `class` are declared to have: what the class, or one it inherits from, says
  /// in so many words (`name: T`, `self.name: T`), and, where a body is gone through as it is
  /// declared, what its methods only give what an annotated parameter was given
  /// (`self.name = name`).
  pub(super) fn attributes_declared(&self, class: usize) -> std::rc::Rc<Vec<(String, Ty)>> {
    let found = self.attributes_declared_now(class);
    if let Some(seen) = self.declared_seen.borrow_mut().as_mut()
      && !seen.iter().any(|(known, _)| *known == class)
    {
      seen.push((class, found.clone()));
    }
    found
  }

  /// [`TyCheck::attributes_declared`], as it is now.
  pub(super) fn attributes_declared_now(&self, class: usize) -> std::rc::Rc<Vec<(String, Ty)>> {
    if let Some(known) = self.attributes_declared.borrow().get(&class) {
      return known.clone();
    }
    let mut found: IndexMap<String, Ty> = IndexMap::default();
    for base in self.classes[class].mro.iter().rev() {
      for (attr, (module, annotation)) in &self.classes[*base].declared {
        let declared = self.resolve(*module, annotation);
        // The class holds a descriptor under the name: an instance has what its `__get__` gives,
        // which is found where it is read, if the class was seen to be given one.
        let descriptor = self.classes[*base].declared_in_body.contains(attr) && self.answers_reads(&declared);
        found.insert(attr.clone(), if descriptor { Ty::External } else { declared });
      }
    }
    if self.methods_of.is_some() {
      for (attr, (ty, made)) in self.attributes_given(class) {
        if !found.contains_key(&attr) && made {
          self.attributes_made.borrow_mut().insert((class, attr.clone()));
        }
        found.entry(attr).or_insert(ty);
      }
    }
    found.retain(|_, ty| *ty != Ty::External);
    let found = std::rc::Rc::new(found.into_iter().collect::<Vec<_>>());
    // Outside such a pass, more may be declared before it is asked again.
    if self.methods_of.is_some() {
      self.attributes_declared.borrow_mut().insert(class, found.clone());
    }
    found
  }

  /// The attributes that methods give objects of `class`, with what their assignments give, each of
  /// them known: what an annotated parameter is declared to be, or what is worked out, and whether
  /// any is. Not one that is set in any other way, by a method of a class
  /// the object may also be of or on anything but `self`, or that a class body binds.
  fn attributes_given(&self, class: usize) -> IndexMap<String, (Ty, bool)> {
    self.attributes_given_why(class, false).0
  }

  /// [`TyCheck::attributes_given`], and, with `explain`, why each attribute a method sets on its
  /// object is not among them, or why none is: where, if at one place, and what.
  pub(super) fn attributes_given_why(&self, class: usize, explain: bool) -> AttributesGiven {
    let mut found: IndexMap<String, Vec<Ty>> = IndexMap::default();
    let mut why: HashMap<String, NotGiven> = HashMap::default();
    let Some(methods_of) = &self.methods_of else {
      return (IndexMap::default(), why, None);
    };
    let family: HashSet<usize> = (0..self.classes.len())
      .filter(|other| self.classes[*other].mro.contains(&class))
      .flat_map(|other| self.classes[other].mro.iter().copied())
      .collect();
    let methods = || family.iter().filter_map(|class| methods_of.get(class)).flatten();
    if methods().all(|id| self.functions[*id].def.on_first.sites.is_empty()) {
      let none = explain.then(|| NotGiven {
        at: None,
        what: format!(
          "no method of `{}`, of a class it inherits from or of one that inherits from it sets \
           anything on its object",
          self.classes[class].name
        ),
      });
      return (IndexMap::default(), why, none);
    }
    // Where `self.attr = ...` is written in method `info`.
    let site = |info: &FuncInfo, at: TextSize| {
      let len = info.def.params.first().map_or(0, |first| first.name.len());
      (info.module, TextRange::at(at, TextSize::from(len as u32)))
    };
    let mut note = |attr: String, at: Option<(usize, TextRange)>, what: &dyn Fn() -> String| {
      if explain {
        why.entry(attr).or_insert_with(|| NotGiven { at, what: what() });
      }
    };
    let mut otherwise: HashSet<String> = HashSet::default();
    let mut updated: HashSet<String> = HashSet::default();
    let mut made: HashSet<String> = HashSet::default();
    for id in methods() {
      let info = &self.functions[*id];
      let on_first = &info.def.on_first;
      let stored = |attr: &str| {
        let class = info.class.map_or("", |class| self.classes[class].name.as_str());
        mangled(class, attr).into_owned()
      };
      if on_first.dynamic {
        let dynamic = explain.then(|| NotGiven {
          at: Some((info.module, info.def.name_span)),
          what: format!(
            "`{}` sets attributes on its object under names that are not known (`setattr`, or \
             through `__dict__`), so what any of them holds is not known",
            info.def.name
          ),
        });
        return (IndexMap::default(), HashMap::default(), dynamic);
      }
      // Set with `setattr`, or on another name for the object.
      for attr in &on_first.stores {
        let times = |names: &mut dyn Iterator<Item = &String>| names.filter(|name| *name == attr).count();
        if times(&mut on_first.sites.iter().map(|(attr, _)| attr)) != times(&mut on_first.stores.iter()) {
          otherwise.insert(stored(attr));
          note(stored(attr), Some((info.module, info.def.name_span)), &|| {
            format!("`{}` sets `{attr}` other than as `self.{attr} = ...`, with `setattr` or on another name", info.def.name)
          });
        }
      }
      for (attr, at) in &on_first.sites {
        let written = on_first.given.iter().find(|(given, _)| given == at).map(|(_, given)| given);
        let worked_out = || {
          let at = (info.module, *at);
          let first = self.attributes_assigned.get(&at).cloned().flatten();
          first.or_else(|| self.attributes_assigned_declared.get(&at).cloned().flatten())
        };
        let given = match written {
          Some(hir::Given::None) => Some(Ty::None),
          Some(hir::Given::Updated) => {
            updated.insert(stored(attr));
            note(stored(attr), Some(site(info, *at)), &|| {
              format!("`{attr}` is changed by an operator here, and what that gives is not worked out unless it only ever holds collections")
            });
            continue;
          }
          Some(hir::Given::Param(name, not_none)) => {
            let param = info.def.params.iter().find(|given| given.name == *name);
            let declared = param.and_then(|param| usable(self.resolve_param(info.module, param, param.annotation.as_ref()?)));
            // Set where a test has ruled out `None`: what is left.
            declared.map(|declared| match not_none {
              true => declared.without_none(),
              false => declared,
            })
          }
          _ => {
            made.insert(stored(attr));
            worked_out().or_else(|| {
              let Some(hir::Given::Called(name)) = written else {
                return None;
              };
              // In a class made in a function, the name may be the function's.
              let in_module = info.class.is_some_and(|class| self.classes[class].made_once);
              in_module.then(|| self.made_by_calling(info.module, name)).flatten()
            })
          }
        };
        match given {
          Some(given) => found.entry(stored(attr)).or_default().push(given),
          None => {
            otherwise.insert(stored(attr));
            note(stored(attr), Some(site(info, *at)), &|| match written {
              Some(hir::Given::Param(name, _)) => format!(
                "`{attr}` is given `{name}` here, which is not annotated, or is declared as something that says nothing of what it has"
              ),
              _ => format!(
                "`{attr}` is given something here that is not known, either when `{}` is gone through on its own or with its parameters holding what they are declared to be",
                info.def.name
              ),
            });
          }
        }
      }
    }
    let mut given = IndexMap::default();
    for (attr, each_given) in found {
      if otherwise.contains(&attr) {
        continue;
      }
      if let Some(elsewhere) = self.where_set_elsewhere(as_written(&attr), class) {
        note(attr.clone(), elsewhere.0, &|| elsewhere.1.clone());
        continue;
      }
      if self.assigned_on_self_outside_methods.contains(as_written(&attr)) {
        note(attr.clone(), None, &|| {
          format!("`{attr}` is set on `self` somewhere other than in a method, where `self` may be any object")
        });
        continue;
      }
      if let Some(binds) = family.iter().find(|class| self.classes[**class].attrs.contains_key(&attr)) {
        let binds = &self.classes[*binds].name;
        note(attr.clone(), None, &|| format!("the body of class `{binds}` binds `{attr}` too"));
        continue;
      }
      let mut each: Vec<Ty> = Vec::new();
      for ty in each_given {
        let members = match ty {
          Ty::Union(members) => members.into_vec(),
          ty => vec![ty],
        };
        for ty in members {
          if !each.contains(&ty) {
            each.push(ty);
          }
        }
      }
      // Changed in place by an operator, a collection is what it was (6.12); what anything else
      // gives is not worked out. And there is more to come of one that is only ever `None`.
      let known = match updated.contains(&attr) {
        true => each.iter().all(Ty::is_collection),
        false => each.iter().any(|ty| *ty != Ty::None),
      };
      if !known {
        if !updated.contains(&attr) {
          note(attr.clone(), None, &|| format!("`{attr}` is only ever given `None` by the methods"));
        }
        continue;
      }
      let ty = match each.len() {
        1 => each.remove(0),
        _ => Ty::Union(each.into()),
      };
      let made = made.contains(&attr);
      given.insert(attr, (ty, made));
    }
    if explain {
      for attr in given.keys() {
        why.remove(attr);
      }
    }
    (given, why, None)
  }

  /// Keeps what `object.attr = value` gives an attribute of the object a method is called on, as its
  /// body is gone through apart from any call (see [`TyCheck::attributes_given`]).
  fn note_attribute_assigned(&mut self, object: ExprId, value: &Ty) {
    if self.call_depth > 0 || !self.is_own_object(object) {
      return;
    }
    let held = self.held_whenever(value);
    let at = (self.current, self.module.span(object).start());
    if self.as_declared {
      self.declared_writes.push(at);
    }
    let replacing = self.as_declared && self.declared_replacing.remove(&at);
    let assigned = match self.as_declared {
      true => &mut self.attributes_assigned_declared,
      false => &mut self.attributes_assigned,
    };
    let before = assigned.get(&at).cloned();
    if replacing {
      assigned.remove(&at);
    }
    let known = assigned.entry(at).or_insert_with(|| held.clone());
    *known = known.take().zip(held).map(|(known, held)| match known == held {
      true => known,
      false => Ty::union([known, held]),
    });
    // What objects of the class are declared to have may be more now.
    if self.as_declared && before.as_ref() != Some(known) {
      self.attributes_declared.borrow_mut().clear();
    }
  }

  /// Keeps what the object of `object.attr = value` may be, where it is not the object a method
  /// is called on, as the body is gone through apart from any call (see
  /// [`TyCheck::where_set_elsewhere`]).
  fn note_stored_on(&mut self, object: ExprId, value: &Ty) {
    if self.call_depth > 0 || self.is_own_object(object) {
      return;
    }
    let classes = self.classes_stored_on(value);
    let at = (self.current, self.module.span(object).start());
    if self.as_declared {
      self.declared_writes.push(at);
    }
    let replacing = self.as_declared && self.declared_replacing.remove(&at);
    let stored = match self.as_declared {
      true => &mut self.stored_on_declared,
      false => &mut self.stored_on,
    };
    let before = stored.get(&at).cloned();
    if replacing {
      stored.remove(&at);
    }
    let known = stored.entry(at).or_insert_with(|| classes.clone());
    *known = known.take().zip(classes).map(|(mut known, classes)| {
      for class in classes {
        if !known.contains(&class) {
          known.push(class);
        }
      }
      known
    });
    if before.as_ref() != Some(known) {
      self.attributes_declared.borrow_mut().clear();
    }
  }

  /// The classes of the project `value` may be an object of, or be: what setting an attribute
  /// on it may change (3.3.2). None for a module, function or value of a builtin type, and
  /// `None` where it may be anything (not known, or of a class from outside the project, which a
  /// class of the project may inherit from).
  fn classes_stored_on(&self, value: &Ty) -> Option<Vec<usize>> {
    match value {
      Ty::Union(members) => {
        let mut classes = Vec::new();
        for member in members.iter() {
          for class in self.classes_stored_on(member)? {
            if !classes.contains(&class) {
              classes.push(class);
            }
          }
        }
        Some(classes)
      }
      Ty::Class { id, .. } => Some(vec![*id]),
      Ty::Module(_) | Ty::Function { .. } | Ty::None => Some(Vec::new()),
      _ => match self.load(value) {
        Ty::Instance { class, .. } => Some(vec![class]),
        _ => None,
      },
    }
  }

  /// Where `attr` is set on something other than `self` that may be an object of `class`, or a
  /// class it inherits from: on an object of any class that `class` and the one it is set on are
  /// both among the bases of, by what the object is where that is known, by what it is declared
  /// to be where that is not, and anywhere else. The place, if it is known, and what is set on.
  fn where_set_elsewhere(&self, attr: &str, class: usize) -> Option<(Option<(usize, TextRange)>, String)> {
    let stores = self.stores_not_on_self.get(attr)?;
    stores.iter().find_map(|(module, at)| {
      let Some(at) = at else {
        return Some((None, format!("`{attr}` is set with `setattr` or deleted somewhere, on an object that is not known")));
      };
      let place = Some((*module, TextRange::empty(*at)));
      let key = (*module, *at);
      let first = self.stored_on.get(&key).cloned().flatten();
      let Some(on) = first.or_else(|| self.stored_on_declared.get(&key).cloned().flatten()) else {
        return Some((place, format!("`{attr}` is set here on an object that is not known, which may be any")));
      };
      let shared = on.iter().find(|on| {
        self
          .classes
          .iter()
          .any(|other| other.mro.contains(on) && other.mro.contains(&class))
      })?;
      let name = &self.classes[*shared].name;
      Some((place, format!("`{attr}` is set here on what may be an object of `{name}`")))
    })
  }

  /// What `value`, given to an attribute, still is whenever the attribute is read: an object of
  /// its class, a list of anything, any number. `None` where that says nothing.
  fn held_whenever(&self, value: &Ty) -> Option<Ty> {
    let unknown = || Box::new(Ty::External);
    Some(match value.undeclared().0 {
      Ty::None => Ty::None,
      Ty::Bool(_) => Ty::Bool(None),
      Ty::Int(_) => Ty::Int(None),
      Ty::Float(_) => Ty::Float(None),
      Ty::Str(_) | Ty::StrAround(_) => Ty::Str(None),
      Ty::Tuple(items) => Ty::Tuple(items.iter().map(|item| self.held_whenever(item).unwrap_or(Ty::External)).collect()),
      Ty::TupleOf(_) => Ty::TupleOf(unknown()),
      Ty::StubInstance(stub, _) => Ty::StubInstance(stub.clone(), Vec::new()),
      Ty::Union(members) => {
        let members: Option<Vec<Ty>> = members.iter().map(|member| self.held_whenever(member)).collect();
        Ty::union(members?)
      }
      Ty::Ref(object) => match object.kind {
        ObjectKind::List => Ty::List(unknown(), None),
        ObjectKind::Set => Ty::Set(unknown()),
        ObjectKind::Dict => match self.dict_class(value) {
          None => Ty::dict(Ty::External, Ty::External),
          Some(Some(Ty::Stub(stub))) => Ty::StubInstance(stub, Vec::new()),
          Some(_) => return None,
        },
        ObjectKind::Instance(class) => {
          let name = self.class_name(class);
          usable(self.object_declared_of(&Ty::Class {
            id: class,
            name: name.into(),
          }))?
        }
        _ => return None,
      },
      _ => return None,
    })
  }

  /// What calling `name`, as it is written in `module`, gives, where it is a class whose objects
  /// calling it makes: one of them. `None` for anything else, and for a collection, of which that
  /// does not say what it holds.
  fn made_by_calling(&self, module: usize, name: &str) -> Option<Ty> {
    let first = name.split('.').next().unwrap_or_default();
    if self.modules[module].rebound_names.iter().any(|rebound| rebound == first) {
      return None;
    }
    let class = match self.named_holder(module, name) {
      Some(class) => class,
      None if self.modules[module].bound_names.contains(&name.to_string()) => return None,
      None => self.stdlib.value(self.stdlib.class_named("builtins", name)?),
    };
    if let Ty::Class { id, .. } = &class
      && self.classes[*id].construction_unknown
    {
      return None;
    }
    let object = usable(self.object_declared_of(&class))?;
    (!object.is_collection()).then_some(object)
  }

  /// What is said of what is found where what is declared was taken on trust.
  fn declared_note(&self) -> &'static str {
    match self.held_made.get() {
      _ if self.held_unseen.get() => UNSEEN_NOTE,
      true => GIVEN_NOTE,
      false => ANNOTATION_NOTE,
    }
  }

  /// Goes through the body of function `id` once more, with each of the parameters in `declared`
  /// holding what its annotation says it is (PEP 484). The first time, they held nothing known, to find what the
  /// body requires of them: that proves a call wrong, whatever is declared. What this finds
  /// besides rests on the annotations, so it is kept apart (see
  /// [`TyCheck::add_found_as_declared`]) and nothing else is taken from it.
  fn check_as_declared(&mut self, def: &'m FunctionDef, id: usize, declared: Vec<(&str, Ty)>) {
    let reported = self.diagnostics[self.current].items.len();
    let (self_calls, late_calls) = (self.self_calls.len(), self.late_calls.len());

    let outer = self.scope.clone();
    { let kept = self.unchanged_here(); self.scope.forget_values(&self.rebound_here(), &kept, &self.steady_names[self.current]); }
    self.bind_tables_bound_later();
    self.scope.handling_floor = self.handling;
    self.undo_marks.push(self.undo_log.len());
    self.checked_marks.push(self.checked_activations.len());
    let mut frame = Frame::for_definition(def.params.iter().map(|param| param.name.as_str()));
    for name in def.vararg.iter().chain(&def.kwarg) {
      frame.vars.insert(name.as_str().into(), Ty::External);
    }
    self.fresh_star_params(def, &mut frame);
    let already = std::mem::replace(&mut self.as_declared, true);
    let relied = (self.relied_on_declared.get(), self.relied_on_unseen.get(), self.callee_relied);
    let held_made = self.held_made.replace(false);
    for (name, ty) in declared {
      frame.hold(name, self.declared_value(&ty));
    }
    let ctx = FnCtx {
      func: Some(id),
      params: def.params.iter().map(|param| param.name.clone()).collect(),
      ..FnCtx::default()
    };
    let wrote_unknown = crate::heap::wrote_unknown_mark();
    self.run_definition(def, id, ctx, frame);
    self.as_declared = already;
    self.relied_on_declared.set(relied.0);
    self.relied_on_unseen.set(relied.1);
    self.callee_relied = relied.2;
    self.scope = outer;
    crate::heap::forget_wrote_unknown_since(wrote_unknown);
    self.undo_definition();

    self.self_calls.truncate(self_calls);
    self.late_calls.truncate(late_calls);
    let found = self.diagnostics[self.current].items.split_off(reported);
    let note = self.declared_note();
    let found = found.into_iter().map(|finding| match finding.is_error() {
      true => finding.unproven_by_types(note),
      false => finding,
    });
    self.found_as_declared[self.current].extend(found);
    self.held_made.set(held_made);
  }

  /// Adds what was found only with parameters taken to be what they are declared to be: none of
  /// it is proven. A `reveal_type` says what is known with the annotations.
  pub(super) fn add_found_as_declared(&mut self) {
    for (diagnostics, found) in self.diagnostics.iter_mut().zip(std::mem::take(&mut self.found_as_declared)) {
      let items = &mut diagnostics.items;
      let revealed: HashSet<TextRange> = found
        .iter()
        .filter(|finding| finding.rule == Rule::RevealType)
        .map(|finding| finding.span)
        .collect();
      items.retain(|item| item.rule != Rule::RevealType || !revealed.contains(&item.span));
      for finding in found {
        let known = items.iter().any(|item| {
          item.span == finding.span
            && item.rule.problem() == finding.rule.problem()
            && (item.rule != Rule::RevealType || *item == finding)
        });
        if !known {
          items.push(finding);
        }
      }
    }
    self.drop_reported_where_raised();
  }

  /// A call that may fail inside what it calls is not reported where what fails there is reported
  /// itself, as in [`TyCheck::report`]: here for what was reported there only later.
  fn drop_reported_where_raised(&mut self) {
    let modules: HashMap<&str, usize> = self.index.paths.iter().enumerate().map(|(id, path)| (path.as_str(), id)).collect();
    let itself = |module: usize, call: &Diagnostic| {
      let Some(raised) = call.labels.first().filter(|_| call.rule == Rule::MayFail) else {
        return false;
      };
      let module = match &raised.file {
        Some(file) => modules.get(file.as_str()).copied(),
        None => Some(module),
      };
      module.is_some_and(|module| {
        self.diagnostics[module].items.iter().any(|found| {
          found.span == raised.span && found.rule != Rule::MayFail && call.message.ends_with(found.message.as_str())
        })
      })
    };
    let kept: Vec<Vec<bool>> = self
      .diagnostics
      .iter()
      .enumerate()
      .map(|(module, diagnostics)| diagnostics.items.iter().map(|item| !itself(module, item)).collect())
      .collect();
    for (diagnostics, kept) in self.diagnostics.iter_mut().zip(kept) {
      let mut kept = kept.into_iter();
      diagnostics.items.retain(|_| kept.next().unwrap_or(true));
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
    if self.quiet > 0 || self.exhausted || self.module.has_syntax_errors {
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
    if unbound.is_none() && through_unfollowed_end && self.call_depth > 0 {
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
    if self.call_depth > 0 {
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
      .filter(|path| !path.elsewhere && path.loops.iter().all(|id| self.loops.contains(id)))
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
    // One function may be several methods (what a decorator wraps each in).
    let mut methods: Vec<usize> = self.methods_iter(class).collect();
    methods.sort_unstable();
    methods.dedup();
    methods
  }

  /// [`TyCheck::methods_of`], one at a time.
  fn methods_iter(&self, class: usize) -> impl Iterator<Item = usize> + '_ {
    self.classes[class]
      .mro
      .iter()
      .flat_map(|class| {
        let info = &self.classes[*class];
        // With what it was given under names not known (see `GIVEN_BY_NAME`).
        let given: Vec<usize> = self.given_by_name(*class).into_iter().flat_map(|given| {
          let mut found = Vec::new();
          given.functions(&mut found);
          found
        }).collect();
        info
          .attrs
          .values()
          .flat_map(|attr| {
            let mut held = Vec::new();
            run_through(attr, &mut held);
            held
          })
          .chain(given)
      })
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
    let ran_before = self.modules_run.len();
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
        kind: ObjectKind::List | ObjectKind::Set | ObjectKind::Dict | ObjectKind::Plain | ObjectKind::FunctionDict,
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
        Ty::List(element, _) | Ty::Set(element) | Ty::Iterable(element) | Ty::Iterator(element) => Some(*element),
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
  /// it certainly passes and those it may (see [`Self::keys_held`]).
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


  /// The keys of the dict that `name` holds, each with what any of its values is, when they
  /// are all known strings: the keywords `f(**name)` passes, and those it may pass. A dict
  /// whose type says what it may hold does not say which keys it does hold, so each may be
  /// passed or not; one followed key by key says which it certainly holds.
  #[allow(clippy::type_complexity)]
  fn keys_held(&self, path: &[String]) -> Option<(Vec<(String, Ty)>, Vec<(String, Ty)>)> {
    let held = &self.held_at(path)?;
    if self.scope.heap.is_declared(held) {
      return None;
    }
    let loaded = self.load(held);
    self.keys_of(&loaded)
  }

  /// [`Self::keys_held`] for what the dict holds, loaded. Of several dicts, a key each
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

  /// `object.attr = value`
  fn assign_attribute(&mut self, object: ExprId, attr: &str, value: Ty) {
    // Only for the write itself, not for a setter or descriptor that may take it instead.
    let plain_update = self.plain_update.take();
    let object_ty = self.infer_expr(object);
    if self.stopped.is_some() {
      return;
    }
    self.plain_update = plain_update;
    self.assign_attribute_of(object, object_ty, attr, value);
  }

  /// [`TyCheck::assign_attribute`], once `object` has been worked out to be `object_ty`.
  pub(super) fn assign_attribute_of(&mut self, object: ExprId, object_ty: Ty, attr: &str, value: Ty) {
    let plain_update = self.plain_update.take();
    self.note_stored_on(object, &object_ty);
    self.note_assigned_on(&object_ty, attr);
    // In a body checked on its own, a write through a name the function does not bind goes to
    // whatever the name holds when the function runs, which is what it is checked against
    // then (see `TyCheck::class_writes_of`).
    if self.scope.is_forgetting()
      && let Expr::Name(name) = &self.module.exprs[object]
    {
      let writing: Vec<usize> = self
        .fn_stack
        .iter()
        .filter_map(|ctx| ctx.func)
        .filter(|func| self.def(*func).free_names.contains(name))
        .collect();
      let write = (name.clone(), attr.to_string());
      for func in writing {
        if !self.functions[func].name_writes.contains(&write) {
          self.functions[func].name_writes.push(write.clone());
        }
      }
    }
    // An attribute the body sets on a parameter is not one the caller has to provide.
    if let Expr::Name(name) = &self.module.exprs[object]
      && self.scope.is_open_param(name)
    {
      self.scope.guard(name, Some(attr));
      self.note_mutated(name);
    }
    if let Ty::Module(module) = &object_ty {
      self.note_replaced(&module.clone(), attr);
    }
    // The attributes of a function that say what it takes and does.
    if matches!(attr, "__defaults__" | "__kwdefaults__" | "__code__") {
      let function = match &object_ty {
        Ty::BoundMethod { function, .. } => function,
        other => other,
      };
      if let Ty::Function { id, .. } = function {
        self.functions[*id].altered = true;
        self.world_epoch += 1;
        self.function_epoch += 1;
      }
    }
    // A `__setattr__` of the project's takes every assignment (3.3.2): called with the object,
    // the name and the value.
    if let Some(class) = object_ty.instance_class()
      && !self.scope.heap.is_declared(&object_ty)
      && let Some(hook) = self.project_hook(class, "__setattr__")
    {
      match hook {
        Some(hook) => {
          let args = vec![object_ty.clone(), Ty::Str(Some(attr.into())), value];
          self.call_write_hook(Some(object), &object_ty, hook, args);
        }
        // Code not followed takes the object and the value.
        None => {
          self.escape_expr(object, &object_ty);
          self.escape(&value);
        }
      }
      return;
    }
    // One of several, and code of the project's takes the write to one of them: each is written
    // to on a path of its own.
    if let Ty::Union(members) = &object_ty
      && members.iter().any(|member| self.takes_write(member, attr))
    {
      let returned = self.on_path_of_each(members.to_vec(), |this, member| {
        match this.takes_write(member, attr) {
          true => this.assign_attribute_of(object, member.clone(), attr, value.clone()),
          false => this.write_attribute(member, attr, &value, false),
        }
        Ty::None
      });
      self.stop_unless_returned(&returned);
      return;
    }
    // A data descriptor of the project's that the class holds under the name: its `__set__`.
    if self.follow_write_hook(&object_ty, attr, &value) {
      return;
    }
    // A property with a setter of the project's: the setter, called with the object and the
    // value.
    if self.follow_property_setter(&object_ty, attr, &value) {
      return;
    }
    // `obj.__dict__ = d` (data model, `object.__dict__`): the dict `d` itself becomes the
    // object's namespace. One that nothing else refers to is as its entries set on the object,
    // emptied.
    if attr == "__dict__" {
      if self.replace_namespace(&object_ty, &value) {
        return;
      }
      self.note_given_unseen_names(&object_ty);
    }
    // `obj.__class__ = C` (data model, `object.__class__`): the object, keeping what it holds,
    // is one of `C`, where `C` lays its objects out as the object's class does.
    if attr == "__class__" && self.replace_class(&object_ty, &value) {
      return;
    }
    // The assignment runs code we do not follow, or makes the object share what it holds with
    // something not followed: forget the object, and the value it was given.
    if self.write_is_hooked(&object_ty, attr) {
      self.escape_expr(object, &object_ty);
      self.escape(&value);
      return;
    }
    self.plain_update = plain_update;
    self.write_attribute(&object_ty, attr, &value, true);
    self.plain_update = None;
    // Whatever else may be the same object, the variable written through certainly is. If what
    // it refers to stands for several objects, the others only may have been written: the
    // variable gets an object of its own that has been.
    if let Expr::Name(name) = &self.module.exprs[object]
      && let Ty::Ref(target) = &object_ty
      && self.scope.heap.is_summary(*target)
      && let Ty::Instance {
        class,
        name: class_name,
        mut attrs,
        partial,
      } = self.scope.heap.contents(*target)
    {
      attrs.insert(attr.to_string(), value);
      let own = self.scope.heap.alloc_standing_for(*target, Ty::Instance {
        class,
        name: class_name,
        attrs,
        partial,
      });
      if let Some(held) = self.scope.lookup_mut(name) {
        *held = own;
      }
    }
  }

  /// Whether class `class` stores what is set on its objects in `__dict__`, and nothing it
  /// inherits does otherwise: no `__slots__`, `__setattr__`, `__getattribute__` or `__dict__` of
  /// its own, and no base outside the project that might have them.
  fn stores_plainly(&self, class: usize) -> bool {
    !self.classes[class].writes_hooked
      && self.project_hook(class, "__setattr__").is_none()
      && self.has_plain_dict(class)
  }

  /// Whether the objects of class `class` keep their attributes in a `__dict__` the project's
  /// code can write into, with nothing in between: no `__slots__`, no `__getattribute__` to
  /// answer for `__dict__`, no `__dict__` of its own, and no base outside the project. A
  /// `__setattr__` does not matter: writing into `__dict__` goes past it (django's
  /// `LazyObject` keeps what it wraps so).
  fn has_plain_dict(&self, class: usize) -> bool {
    let info = &self.classes[class];
    !info.outside
      && !info.reads_hooked
      && info.mro.iter().all(|base| {
        let base = &self.classes[*base];
        base.slots.is_empty() && !base.slots_unknown
      })
      && self.class_attribute(class, "__dict__").is_none()
  }

  /// `obj.__dict__[name] = value`, where `obj` is a variable holding one object of a class
  /// that stores attributes plainly ([`TyCheck::stores_plainly`]): the key, worked out, and
  /// whether it was a name known, so that the object now holds `value` under it, as Python
  /// puts it there, past anything the class holds under the name (django's
  /// `cached_property.__get__`). `None`, with nothing evaluated, where it is not that.
  fn store_in_instance_dict(&mut self, owner: ExprId, index: ExprId, value: &Ty) -> Option<(Ty, bool)> {
    let Some(Ty::Ref(target)) = self.peek_name(owner) else {
      return None;
    };
    let ObjectKind::Instance(class) = target.kind else {
      return None;
    };
    if self.scope.heap.is_summary(target) || !self.has_plain_dict(class) {
      return None;
    }
    let key = self.infer_expr(index);
    let Ty::Str(Some(name)) = &key else {
      return Some((key, false));
    };
    let name = name.clone();
    self.infer_expr(owner);
    self.write_attribute(&Ty::Ref(target), &name, value, true);
    Some((key, true))
  }

  /// `obj.__class__ = value`, where `obj` is one object of a class of the project and `value` a
  /// class of the project laid out as it is: both store attributes plainly, with no `__slots__`,
  /// and inherit from nothing outside the project. Every reference to an object says its class,
  /// so only one that no other object, and no variable but those of the function running,
  /// refers to is changed. Whether it was that, and has been done.
  fn replace_class(&mut self, object_ty: &Ty, value: &Ty) -> bool {
    let (
      Ty::Ref(
        target @ ObjectRef {
          kind: ObjectKind::Instance(class),
          ..
        },
      ),
      Ty::Class { id: new, name: new_name },
    ) = (object_ty, value)
    else {
      return false;
    };
    let laid_out_plainly = |class: usize| {
      !self.is_opaque(class)
        && self.classes[class].mro.iter().all(|base| {
          let info = &self.classes[*base];
          self.stores_plainly(*base)
            && info.slots.is_empty()
            && !info.slots_unknown
            && !info.outside
            && !info.holds_dict
            && info.wraps_function.is_none()
            && !info.metatype
            && !self.library_class_of.contains_key(base)
        })
    };
    let heap = &self.scope.heap;
    if heap.is_summary(*target)
      || heap.is_declared(object_ty)
      || !laid_out_plainly(*class)
      || !laid_out_plainly(*new)
      || heap.refers_since(0, target.id)
      || self.scope.refers_to_elsewhere(target.id)
    {
      return false;
    }
    let Ty::Instance { attrs, partial, .. } = heap.contents(*target) else {
      return false;
    };
    let (id, new, new_name) = (target.id, *new, new_name.clone());
    self.scope.heap.store(
      *target,
      Ty::Instance {
        class: new,
        name: new_name,
        attrs,
        partial,
      },
    );
    self.scope.rekind_running(id, ObjectKind::Instance(new));
    true
  }

  /// `obj.__dict__ = value`, where `obj` is one object of a class of the project that stores
  /// attributes plainly and `value` a dict that nothing else refers to, its keys strings written
  /// out: the object holds what the dict does, and nothing else. Whether it was that, and has
  /// been done. Otherwise the object would share its namespace with whatever holds the dict.
  fn replace_namespace(&mut self, object_ty: &Ty, value: &Ty) -> bool {
    let (
      Ty::Ref(
        target @ ObjectRef {
          kind: ObjectKind::Instance(class),
          ..
        },
      ),
      Ty::Ref(dict),
    ) = (object_ty, value)
    else {
      return false;
    };
    let heap = &self.scope.heap;
    if heap.is_summary(*target)
      || heap.is_summary(*dict)
      || heap.is_declared(object_ty)
      || heap.is_declared(value)
      || !self.stores_plainly(*class)
    {
      return false;
    }
    let Ty::Dict {
      entries: Some(entries),
      ..
    } = heap.contents(*dict)
    else {
      return false;
    };
    if heap.refers_since(0, dict.id) || self.scope.refers_to(dict.id) {
      return false;
    }
    let mut attrs = crate::hash::IndexMap::default();
    for (key, entry) in entries.iter() {
      let ty::Key::Str(name) = key else {
        return false;
      };
      let held = match entry.present {
        true => entry.value.clone(),
        false => Ty::union(vec![entry.value.clone(), Ty::Absent]),
      };
      attrs.insert(name.to_string(), held);
    }
    let Ty::Instance { class, name, .. } = heap.contents(*target) else {
      return false;
    };
    self.scope.heap.store(
      *target,
      Ty::Instance {
        class,
        name,
        attrs: attrs.into(),
        partial: false,
      },
    );
    true
  }

  /// `obj.__dict__ = src.__dict__.copy()` (or `dict(src.__dict__)`): `obj` now has what `src`
  /// has set on it, the same values under the same names. How an object is copied without
  /// running `__init__`, after `cls.__new__(cls)` (peewee's `clone`). Only for two variables
  /// that each hold one object, of classes of the project that store attributes plainly.
  /// Whether it was that, and has been done; otherwise nothing has been inferred.
  fn copy_instance_dict(&mut self, object: ExprId, value: ExprId) -> bool {
    let exprs = &self.module.exprs;
    let copied = match &exprs[value] {
      Expr::Call {
        callee,
        args,
        keywords,
      } if keywords.is_empty() => match (&exprs[*callee], args.as_slice()) {
        (Expr::Attribute { object, attr }, []) if attr == "copy" => *object,
        (Expr::Name(name), [dict])
          if name == "dict"
            && self.scope.lookup(name).is_none()
            && !self.module.bound_names.contains(name) =>
        {
          *dict
        }
        _ => return false,
      },
      _ => return false,
    };
    let (
      Expr::Attribute {
        object: source,
        attr: dict,
      },
      Expr::Name(target_name),
    ) = (&exprs[copied], &exprs[object])
    else {
      return false;
    };
    let Expr::Name(source_name) = &exprs[*source] else {
      return false;
    };
    if dict != "__dict__" {
      return false;
    }
    let (Some(Ty::Ref(source)), Some(Ty::Ref(target))) = (
      self.scope.lookup(source_name).cloned(),
      self.scope.lookup(target_name).cloned(),
    ) else {
      return false;
    };
    let (ObjectKind::Instance(source_class), ObjectKind::Instance(target_class)) =
      (source.kind, target.kind)
    else {
      return false;
    };
    let plain = |class: usize| self.stores_plainly(class);
    if self.scope.heap.is_summary(target) || !plain(source_class) || !plain(target_class) {
      return false;
    }
    let (Ty::Instance { attrs, partial, .. }, Ty::Instance { class, name, .. }) = (
      self.scope.heap.contents(source),
      self.scope.heap.contents(target),
    ) else {
      return false;
    };
    self.scope.heap.store(
      target,
      Ty::Instance {
        class,
        name,
        attrs,
        partial,
      },
    );
    true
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
      self.scope.constrain_param(name, dunder);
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
        kind: kind @ (ObjectKind::List | ObjectKind::Set | ObjectKind::Dict),
        ..
      }) => {
        self.load(actual);
        let lacks = match kind {
          ObjectKind::List => LIST_LACKS,
          ObjectKind::Set => SET_LACKS,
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
      self.relied_on_declared.set(true);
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
  /// too: its fields come first, and are not written out here.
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
    match &dataclass.init {
      Some(init)
        if !self.classes[id].mro[1..].iter().any(|base| self.classes[*base].dataclass)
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
      let outside = self.relied_on_declared.replace(false);
      let ty = self.infer_expr(expr);
      let relied = self.relied_on_declared.replace(outside);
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
      if self.stopped.is_some() {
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
    let Some(Ty::Descriptor(DescriptorKind::Property(Some(setter), _), _)) =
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
  /// among them (see `TyCheck::methods_of`).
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
    let id = |function: &Ty| match function {
      Ty::Function { id, .. } => Some(*id),
      _ => None,
    };
    match (attr.as_str(), added) {
      ("getter", Some(function @ Ty::Function { .. })) => Some(Ty::Descriptor(
        DescriptorKind::Property(*setter, *deleter),
        Box::new(function),
      )),
      ("setter", Some(function)) => {
        if id(&function).is_none() {
          self.escape(&function);
        }
        Some(Ty::Descriptor(DescriptorKind::Property(id(&function), *deleter), getter.clone()))
      }
      ("deleter", Some(function)) => {
        if id(&function).is_none() {
          self.escape(&function);
        }
        Some(Ty::Descriptor(DescriptorKind::Property(*setter, id(&function)), getter.clone()))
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

  /// Whether `object` is an object whose class may have code take an assignment to
  /// `object.attr`: a `__setattr__`, or a `__set__` or a property's setter it holds there.
  fn takes_write(&self, object: &Ty, attr: &str) -> bool {
    object.instance_class().is_some_and(|class| {
      (!self.scope.heap.is_declared(object) && self.project_hook(class, "__setattr__").is_some())
        || self.write_is_hooked(object, attr)
    })
  }

  /// Whether assigning `object.attr` may run code rather than store the value: the class
  /// intercepts attribute assignment, the attribute is `__class__` or `__dict__`, or the class
  /// has something under that name that may be a property or other descriptor. Any other
  /// `__dunder__` (`self.__name__ = name`, as peewee's `Table` does; its `__data__`) is stored
  /// like any other attribute.
  fn write_is_hooked(&self, object: &Ty, attr: &str) -> bool {
    self.write_is_hooked_as(object, attr, false)
  }

  /// [`TyCheck::write_is_hooked`]; `past_setattr` as for [`TyCheck::follow_write_hook_as`]:
  /// the class's `__setattr__` and `__delattr__` take no part.
  fn write_is_hooked_as(&self, object: &Ty, attr: &str, past_setattr: bool) -> bool {
    // What an object is, rather than something it holds. Any other `__dunder__` written on an
    // object is held like any other attribute: Python looks for special methods on the class.
    const CHANGES_OBJECT: &[&str] = &["__class__", "__dict__"];
    match object {
      Ty::Instance { class, .. }
      | Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) => {
        CHANGES_OBJECT.contains(&attr)
          || (self.classes[*class].writes_hooked && !past_setattr)
          || (self.class_attribute(*class, attr).is_some_and(Ty::says_nothing)
            && !self.plain_class_value(*class, attr))
          || self.held_on_each_path(*class, attr).iter().any(|held| match held {
            // A property takes the write (and raises without a setter); a `staticmethod` or
            // `classmethod` defines no `__set__`, so the value goes on the object.
            Ty::Descriptor(DescriptorKind::Property(..), _) => true,
            Ty::Descriptor(..) => false,
            // An object of a class that defines `__set__` or `__delete__` (a data descriptor)
            // takes the write; one whose class certainly defines neither leaves it to the
            // object, as any other value the class holds does.
            Ty::Ref(ObjectRef {
              kind: ObjectKind::Instance(held),
              ..
            }) => !self.certainly_not_data_descriptor(*held),
            _ => false,
          })
      }
      Ty::Union(members) => members
        .iter()
        .any(|member| self.write_is_hooked_as(member, attr, past_setattr)),
      _ => false,
    }
  }

  /// What a class has for `hook` (`__setattr__`, `__delattr__`), defined or inherited: what
  /// Python calls for each assignment or deletion of an attribute of its objects (3.3.2).
  /// `Some(Some(function))` for a function of the project's, `Some(None)` for one not followed
  /// (from outside the project, or given up on), `None` for `object`'s own.
  pub(super) fn project_hook(&self, class: usize, hook: &str) -> Option<Option<usize>> {
    match self.class_attribute(class, hook)? {
      Ty::Function { id, .. } => Some(Some(*id)),
      _ => Some(None),
    }
  }

  /// Calls `hook`, a `__setattr__` or `__delattr__` of the project, with `args`, for an
  /// assignment or deletion on `object_ty`: what it does is what happens. Where it is not
  /// followed, it may do anything to the object, which is forgotten.
  pub(super) fn call_write_hook(&mut self, object: Option<ExprId>, object_ty: &Ty, hook: usize, args: Vec<Ty>) {
    match self.call_value(hook, args) {
      Some(returned) => self.stop_unless_returned(&returned),
      None => {
        self.run_unseen(hook);
        match object {
          Some(object) => self.escape_expr(object, object_ty),
          None => self.escape(object_ty),
        }
      }
    }
  }

  /// `object.__setattr__(object, attr, value)`: assigns as the default does, past whatever
  /// `__setattr__` the class has: a data descriptor of the class takes it, or a property's
  /// setter; otherwise it goes in the object's `__dict__`.
  pub(super) fn default_assign(&mut self, object: Option<ExprId>, object_ty: &Ty, attr: &str, value: Ty) {
    if self.follow_write_hook_as(object_ty, attr, &value, true)
      || self.follow_property_setter_as(object_ty, attr, &value, true)
    {
      return;
    }
    if self.write_is_hooked_as(object_ty, attr, true) {
      match object {
        Some(object) => self.escape_expr(object, object_ty),
        None => self.escape(object_ty),
      }
      return;
    }
    self.write_attribute(object_ty, attr, &value, true);
  }

  /// Whether `object` is an instance that certainly holds `attr` itself.
  fn holds_own(&self, object: &Ty, attr: &str) -> bool {
    matches!(
      self.load(object),
      Ty::Instance { attrs, .. } if attrs.get(attr).is_some_and(|held| held.without_absent().is_none())
    )
  }

  /// Whether `value` is an object of the project that is certainly not a data descriptor: see
  /// [`TyCheck::certainly_not_data_descriptor`].
  fn certainly_not_data_descriptor_object(&self, value: &Ty) -> bool {
    matches!(value, Ty::Ref(object) if matches!(object.kind, ObjectKind::Instance(_)))
      && !self.scope.heap.is_declared(value)
      && self.class_of(value).is_some_and(|class| self.certainly_not_data_descriptor(class))
  }

  /// Whether an object of `class` is certainly not a data descriptor: the class, a plain one of
  /// the project's, defines neither `__set__` nor `__delete__`, itself or through its bases.
  fn certainly_not_data_descriptor(&self, class: usize) -> bool {
    self.reads_plainly(class)
      && !self.is_opaque(class)
      && self.class_attribute(class, "__set__").is_none()
      && self.class_attribute(class, "__delete__").is_none()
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
        let awaited = std::mem::take(&mut self.awaiting_value);
        Some(self.unseen_return(id, awaited))
      }
      Ty::Function { id, .. } => {
        let id = *id;
        let awaited = self.awaiting_value;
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
          } if entries.values().any(|entry| entry.present) && !self.stands_for_several(ty) => {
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
    match self.call_dunder(ty, "__len__", Vec::new())? {
      Ty::Int(Some(length)) => Some(length != 0),
      _ => None,
    }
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
      Ty::List(elements, _) | Ty::Set(elements) if *elements == Ty::Never => Some(0),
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
  fn stands_for_several(&self, ty: &Ty) -> bool {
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

  /// Sets `attr` on the object(s) `object` stands for. When it is exactly one object (and
  /// `certain`: `object` is not one of several possibilities), that object gets the value.
  /// Anything else that may be the object written to holds the value or what it held before
  /// (3.1, 7.2): the objects that stand for any of its class, and every object of the class when
  /// it is not known which one is written. Which, is a guess, so it is lost (see [`Ty::lost`]):
  /// still what it was if it is that, and nothing is reported of it.
  fn write_attribute(&mut self, object: &Ty, attr: &str, value: &Ty, certain: bool) {
    match object {
      // Set on a function, it goes in the function's `__dict__` (data model 3.2), unless it is
      // one of the attributes every function has, which are not kept there.
      Ty::Function { id, dict, .. } => {
        if matches!(attr, "__name__" | "__qualname__" | "func_name") {
          self.functions[*id].renamed = true;
        }
        if FUNCTION_SLOTS.contains(&attr) {
          return;
        }
        let Some(dict) = dict else {
          // Which run of its `def` made it is not known: whatever was set is not followed.
          self.functions[*id].attrs_lost = true;
          self.forget_held(value);
          return;
        };
        let dict = Ty::Ref(*dict);
        let before = self.scope.heap.contents_of(&dict);
        self.assign_item_into(&dict, Ty::Str(Some(attr.into())), value.clone());
        // One of several it may be: set there, or not.
        if !certain
          && let (Some(before), Ty::Ref(target)) = (before, &dict)
        {
          let after = self.scope.heap.contents(*target);
          self.scope.heap.store(*target, before.join(&after));
        }
      }
      Ty::Ref(target) if matches!(target.kind, ObjectKind::Instance(_)) => {
        let target = *target;
        let exact = certain && !self.scope.heap.is_summary(target);
        // It may be held, from here on, by something nothing is known about: what is done to it
        // through there will not be seen.
        let mut held_unseen = self.scope.heap.hides_values(target);
        if exact {
          match self.scope.heap.contents(target) {
            Ty::Instance {
              class,
              name,
              mut attrs,
              partial,
            } => {
              attrs.insert(attr.to_string(), value.clone());
              let contents = Ty::Instance {
                class,
                name,
                attrs,
                partial,
              };
              self.scope.heap.store(target, contents);
            }
            // Nothing is known about the object; it holds the value all the same.
            _ => {
              crate::heap::note_wrote_unknown(target.id);
              held_unseen = true;
            }
          }
        }
        for other in self.scope.heap.may_be(target) {
          if exact && other.id == target.id {
            continue;
          }
          let Ty::Instance {
            class,
            name,
            mut attrs,
            partial,
          } = self.scope.heap.contents(other)
          else {
            held_unseen |= !exact;
            continue;
          };
          // Not a union of old and new alone: a guessed possibility must not be reported on as
          // if a path led to it.
          let before = attrs.get(attr).cloned();
          if before.as_ref() == Some(value) {
            continue;
          }
          let before = before.unwrap_or_else(|| Ty::unlisted(partial));
          let lost = Ty::union([before.clone(), value.clone(), Ty::External]);
          if lost == before {
            continue;
          }
          attrs.insert(attr.to_string(), lost);
          let contents = Ty::Instance {
            class,
            name,
            attrs,
            partial,
          };
          self.scope.heap.store(other, contents);
        }
        if held_unseen {
          self.forget_held(value);
        }
      }
      Ty::Module(module) => match self.index.module(module) {
        Some(id) => {
          let value = match (certain, self.scope.module_variable(id, attr)) {
            (true, _) => value.clone(),
            // One of several it may be: given the value, or as it was.
            (false, before) => Ty::union([before.cloned().unwrap_or(Ty::External), value.clone()]),
          };
          self.scope.set_module_variable(id, attr, value);
        }
        // A module of the standard library, not followed.
        None => self.forget_held(value),
      },
      // Stored somewhere we do not follow: what is done to it through there will not be seen.
      Ty::External | Ty::Error => self.forget_held(value),
      Ty::Class { id, .. } => {
        let id = *id;
        self.patch_class(id);
        if !plain_value(value)
          && self.plain_update.as_deref() != Some(attr)
          && !self.classes[id].impure_writes.iter().any(|name| name == attr)
        {
          self.classes[id].impure_writes.push(attr.to_string());
        }
        // Written now, on this path (at module level, or in a call being followed): the class
        // holds the value on this path, as an object would.
        if !self.scope.is_forgetting()
          && !changes_class(attr)
          && !self.classes[id].volatile.iter().any(|name| name == attr)
        {
          let before = self.own_class_attribute(id, attr);
          let value = match certain {
            true => value.clone(),
            // One of several it may be: given the value, or as it was (`Absent` for nothing).
            false => Ty::union([value.clone(), before.clone().unwrap_or(Ty::Absent)]),
          };
          self.scope.note_class_attr_before(id, attr, before);
          self.scope.set_class_attr(id, attr, value);
          return;
        }
        // In a function definition, whose body runs only where the function is called (8.7):
        // what it was given is not known, and the class holds it only from then on. What it
        // holds where the function is called is the call's to set, or its summary's to give up;
        // a body checked on its own, running at a time not known, does not know what it finds.
        self.forget_held(value);
        for ctx in &self.fn_stack {
          if let Some(func) = ctx.func {
            let write = (id, attr.to_string());
            if !self.functions[func].class_writes.contains(&write) {
              self.functions[func].class_writes.push(write);
            }
          }
        }
        if changes_class(attr) {
          // `__bases__`, `__class__` and the like change what the class is.
          self.classes[id].replaced = true;
          self.classes[id].changed_in_project = true;
          crate::heap::giving_up_for("its `__bases__`, `__class__` or the like assigned", || {
            self.note_class_given_up(id)
          });
        }
        if self.scope.is_forgetting() && !changes_class(attr) {
          let info = &mut self.classes[id];
          if !info.written_in_bodies.iter().any(|name| name == attr) {
            info.written_in_bodies.push(attr.to_string());
          }
          return;
        }
        if self.classes[id].attrs.get(attr) != Some(value) {
          self.class_attr_unknown(id, attr);
        }
      }
      // Any of several objects: each only may be the one written, unless they are
      // alternatives, only one of which exists on any path.
      Ty::Union(members) => {
        let exact = certain && self.scope.heap.alternatives_of(members).is_some();
        for member in members {
          self.write_attribute(member, attr, value, exact);
        }
      }
      _ => {}
    }
  }

  /// What expression `id` evaluates to. Where working it out raises, on every path from the
  /// start of the statement, the rest of the statement does not run: nothing after it is
  /// evaluated, and the statement ends there (see [`TyCheck::infer_stmt`]).
  fn infer_expr(&mut self, id: ExprId) -> Ty {
    if self.stopped.is_some() {
      return Ty::Never;
    }
    if !self.given.is_empty()
      && let Some(given) = self.given(id)
    {
      if given.relied {
        self.relied_on_declared.set(true);
      }
      return given.ty.clone();
    }
    // What this expression is worked out from. If any of it was taken on trust from an
    // annotation, so is the result.
    let outside = self.relied_on_declared.replace(false);
    let site = crate::heap::note_site(self.current, self.module.span(id));
    let made_at = crate::heap::enter_expression((self.current, u32::from(id.into_raw())));
    let ty = self.infer_expression(id);
    crate::heap::leave_expression(made_at);
    crate::heap::restore_site(site);
    let relied = self.relied_on_declared.get();
    self.relied_on_declared.set(outside || relied);
    let mut ty = if relied { ty.declared() } else { ty };
    if self.asked_before(id, &ty) {
      ty = Ty::External;
    }
    if ty == Ty::None && self.refusing_none.is_some() {
      self.note_refused_none(id);
    }
    // A variable may hold what no path gives it (the element of a loop over nothing); anything
    // else with no value is code that ran and never gave one.
    if ty == Ty::Never && !matches!(self.module.exprs[id], Expr::Name(_)) {
      self.stop_here();
    }
    if self.raises_watched > 0 && self.not_known(&ty) {
      self.may_raise_anything();
    }
    if crate::heap::explaining() {
      self.explained_values.insert((self.current, id), ty.clone());
    }
    ty
  }

  /// Something the statement being inferred evaluates, or runs by itself (a special method),
  /// raised: the statement ends here, if this is on every path from its start. On some paths
  /// only, it goes on from the others.
  pub(super) fn stop_here(&mut self) {
    if self.stopped.is_none()
      && self.statement_began == Some((self.depth(), self.scope.current_frame().activation))
    {
      self.stopped = Some(Box::new(self.scope.clone()));
      self.stopped_held = crate::heap::stores_held();
    }
  }

  /// Runs `work` for one of several things the statement may do here, from a state of its own
  /// that is joined with the others': what raises in it does not end the statement.
  pub(super) fn as_one_of_several<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
    let began = self.statement_began.take();
    let result = work(self);
    self.statement_began = began;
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
    if self.raises_watched > 0 {
      self.raises.anything += 1;
    }
  }

  /// A module may not have been found, or not bound a name imported from it: what is being
  /// gone through may have raised `ImportError` (see [`Raises`]).
  pub(super) fn may_raise_import(&mut self) {
    if self.raises_watched > 0 {
      self.raises.import += 1;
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
      // A generator expression held in the name until here, where it is gone through, or
      // handed on to be (6.2.8): it runs here, if at all.
      Expr::Name(name)
        if !self.held_generators.is_empty()
          && self.held_generators.contains_key(&(
            self.current,
            self.scope.current_frame().activation,
            module.span(id),
          )) =>
      {
        self.check_bound(name, id, "read");
        let key = (self.current, self.scope.current_frame().activation, module.span(id));
        let (comprehension, first) = self.held_generators.remove(&key).expect("held, checked above");
        let now = self.consumed_now == Some(id);
        if now {
          self.consumed_now = None;
        }
        let into_dict = now && self.pairs_wanted.take() == Some(id);
        let stops_when = match self.stops_when {
          Some((handed, truthy)) if now && handed == id => {
            self.stops_when = None;
            Some(truthy)
          }
          _ => None,
        };
        self.comprehension_from(comprehension, first, now, into_dict, stops_when)
      }
      Expr::Name(name) => {
        self.check_bound(name, id, "read");
        match self.scope.lookup(name) {
          Some(held) => held.clone(),
          // A builtin class, as a value (`basestring = str`, `defaultdict(list)`): the class
          // its stub declares.
          None if call::BUILTIN_CLASSES.contains(&name.as_str())
            && !module.bound_names.contains(name) =>
          {
            self
              .stdlib
              .class_named("builtins", name)
              .map(|class| self.stdlib.value(class))
              .unwrap_or(Ty::External)
          }
          // Python 2's `basestring`, the class `str` and `unicode` both inherit from: for what
          // a value is an instance of, `str`, since a string of either kind is one and nothing
          // else is. (Not `unicode`, which a Python 2 `str` is not an instance of, nor `long`,
          // which a small `int` is not.)
          None if name == "basestring" && !module.bound_names.contains(name) => self
            .stdlib
            .class_named("builtins", "str")
            .map(|class| self.stdlib.value(class))
            .unwrap_or(Ty::External),
          // Any other class the builtins module defines (4.2.2): `object`, `BaseException`
          // and the exceptions, `property`. Python 2's names that its stub lacks stay unknown.
          None if !module.bound_names.contains(name)
            && let Some(class) = self.stdlib.class_named("builtins", name) =>
          {
            self.stdlib.value(class)
          }
          // A name that resolves nowhere is checked on its own (`name::undefined`).
          None => Ty::External,
        }
      }
      Expr::Attribute { object, attr } => {
        let object_ty = self.infer_expr(*object);
        self.infer_attribute(id, *object, &object_ty, attr)
      }
      Expr::Call {
        callee,
        args,
        keywords,
      } => {
        if let (Expr::Attribute { object, attr }, [arg]) = (&module.exprs[*callee], args.as_slice())
          && attr == "join"
          && matches!(module.exprs[*object], Expr::Str(_))
        {
          self.runs_through(*arg);
        }
        // A generator it makes is gone through at once, by the builtin it is handed to.
        let now = self.consumed_now.take() == Some(id);
        let outer = std::mem::replace(&mut self.generator_now, now);
        let ty = self.infer_call(id, *callee, args, keywords, None);
        self.generator_now = outer;
        ty
      }
      // Laid out, as any is that was not lowered as a fallback (see `hir::Spread`).
      Expr::UnpackingCall {
        callee,
        values,
        spread,
        forwarded: false,
      } if !spread.rest.is_empty() || !spread.mappings.is_empty() => {
        let outer = std::mem::replace(&mut self.generator_now, false);
        let ty = self.infer_call(
          id,
          *callee,
          &spread.args,
          &spread.keywords,
          Some(call::Unpacked::Spread(spread, values)),
        );
        self.generator_now = outer;
        ty
      }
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
      } => {
        // What the function was given, if it runs for a call that is followed: handed on as
        // it was given. And the keys of a dict unpacked, if they are known. Otherwise the
        // call is not modelled.
        let given = match (*star || *double_star, self.fn_stack.last()) {
          (false, _) => Some(call::Handed::default()),
          (true, ctx) => ctx.and_then(|ctx| ctx.given.clone()),
        };
        let unpacked = match mapping {
          Some(name) => self.keys_held(name),
          None => Some((Vec::new(), Vec::new())),
        };
        let items = match sequence {
          Some(name) => self.items_held(name),
          None => Some((Vec::new(), None)),
        };
        match (given, items, unpacked, &module.exprs[*call]) {
          (
            Some(given),
            Some((items, rest)),
            Some((certain, mut maybe_keywords)),
            Expr::Call {
              callee,
              args,
              keywords,
            },
          ) => {
            if *double_star {
              maybe_keywords.extend(given.maybe_keywords);
            }
            let (positional, rest) = if *star {
              (given.positional, given.rest)
            } else {
              (items, rest)
            };
            let handed = call::Handed {
              positional,
              rest,
              keywords: if *double_star {
                given.keywords.into_iter().chain(certain).collect()
              } else {
                certain
              },
              maybe_keywords,
            };
            let outer = std::mem::replace(&mut self.generator_now, false);
            let ty = self.infer_call(
              *call,
              *callee,
              args,
              keywords,
              Some(call::Unpacked::Handed(handed, *fallback)),
            );
            self.generator_now = outer;
            ty
          }
          _ => self.infer_expr(*fallback),
        }
      }
      Expr::List(items) => {
        for item in items {
          self.note_alias(*item);
        }
        let items: Vec<Ty> = items.iter().map(|item| self.infer_expr(*item)).collect();
        self.alloc(Ty::list_of(items))
      }
      Expr::Set(items) => {
        let elements = self.infer_elements(items);
        self.hashed_each(&elements);
        let elements = self.strings_written(items).unwrap_or(elements);
        self.alloc(Ty::Set(Box::new(elements)))
      }
      Expr::Tuple(items) => {
        for item in items {
          self.note_alias(*item);
        }
        Ty::Tuple(items.iter().map(|item| self.infer_expr(*item)).collect())
      }
      // `[first, *rest]`: a tuple, list or `range` of known items unpacked gives those, in
      // order; anything else that can be gone through, its elements, how many not known.
      Expr::UnpackingDisplay { kind, items } => {
        let mut known: Option<Vec<Ty>> = Some(Vec::new());
        let mut elements = Vec::new();
        for (item, unpacked) in items {
          if !*unpacked {
            self.note_alias(*item);
            let ty = self.infer_expr(*item);
            elements.push(ty.clone());
            if let Some(known) = &mut known {
              known.push(ty);
            }
            continue;
          }
          let ty = self.read_only(*item);
          match self.items_unpacked(&ty) {
            Some(items) => {
              elements.extend(items.iter().cloned());
              if let Some(known) = &mut known {
                known.extend(items);
              }
            }
            None => {
              let held = self.load(&ty);
              if !call::known_empty(&held) {
                elements.push(self.elements_consumed(*item, &ty, held));
              }
              known = None;
            }
          }
        }
        match (kind, known) {
          (hir::DisplayKind::Tuple, Some(items)) => Ty::Tuple(items),
          (hir::DisplayKind::Tuple, None) => {
            Ty::Iterable(Box::new(collections::element_of(elements)))
          }
          (hir::DisplayKind::List, Some(items)) => self.alloc(Ty::list_of(items)),
          (hir::DisplayKind::List, None) => self.alloc(Ty::List(
            Box::new(collections::element_of(elements)),
            None,
          )),
          (hir::DisplayKind::Set, _) => {
            let elements = collections::element_of(elements);
            self.hashed_each(&elements);
            self.alloc(Ty::Set(Box::new(elements)))
          }
        }
      }
      // `{**defaults, "k": v}`: a dict of known keys unpacked puts those, in order, as if
      // written out; any other leaves which keys it holds not known.
      Expr::UnpackingDict(items) => {
        let mut key_tys = Vec::new();
        let mut value_tys = Vec::new();
        let mut entries = Some(ty::Shared::new(ty::Entries::default()));
        let mut known = None;
        for (key, value) in items {
          let Some(key) = key else {
            let ty = self.read_only(*value);
            match self.keys_unpacked(&ty) {
              Some((certain, maybe)) if maybe.is_empty() => {
                for (name, value) in certain {
                  let key = Ty::Str(Some(name.into()));
                  (entries, known) =
                    collections::put_in(entries.as_deref(), known.as_deref(), &key, &value, &|key: &Ty| self.dict_key(key));
                  key_tys.push(key);
                  value_tys.push(value);
                }
              }
              _ => {
                // What was put in before, as an `update` with the dict leaves it.
                let before = Ty::Dict {
                  key: Box::new(Ty::Never),
                  value: Box::new(Ty::Never),
                  entries: entries.take(),
                  known: known.take(),
                };
                let unpacked = self.load(&ty);
                known = collections::updated_known(&before, &unpacked);
                match unpacked {
                  Ty::Dict { key, value, .. } => {
                    key_tys.push(*key);
                    value_tys.push(*value);
                  }
                  _ => {
                    // `{**globals()}`: what the module holds, gone through.
                    let mut namespaces = Vec::new();
                    ty.namespaces(&mut namespaces);
                    for name in namespaces {
                      self.namespace_gone_through(&name);
                    }
                    key_tys.push(Ty::External);
                    value_tys.push(Ty::External);
                  }
                }
              }
            }
            continue;
          };
          self.note_alias(*value);
          let key = self.infer_expr(*key);
          let value = self.infer_expr(*value);
          self.hashed(&key);
          (entries, known) =
            collections::put_in(entries.as_deref(), known.as_deref(), &key, &value, &|key: &Ty| self.dict_key(key));
          key_tys.push(key);
          value_tys.push(value);
        }
        self.alloc(Ty::Dict {
          key: Box::new(collections::element_of(key_tys)),
          value: Box::new(collections::element_of(value_tys)),
          entries,
          known,
        })
      }
      Expr::Dict(items) => {
        let (keys, values): (Vec<ExprId>, Vec<ExprId>) = items.iter().copied().unzip();
        // Evaluate in source order: key, value, key, value.
        let mut key_tys = Vec::new();
        let mut value_tys = Vec::new();
        for (key, value) in keys.into_iter().zip(values) {
          self.note_alias(value);
          key_tys.push(self.infer_expr(key));
          value_tys.push(self.infer_expr(value));
        }
        for key in &key_tys {
          self.hashed(key);
        }
        // With every key a string written out, what each holds is known.
        // One of a few known keys: an entry under each that may be there. A display of more keys
        // than are followed is not gone through for them.
        let (mut entries, mut known) = (None, None);
        if key_tys.len() <= ty::MAX_ENTRIES {
          entries = Some(ty::Shared::new(ty::Entries::default()));
          for (key, value) in key_tys.iter().zip(&value_tys) {
            (entries, known) =
              collections::put_in(entries.as_deref(), known.as_deref(), key, value, &|key: &Ty| self.dict_key(key));
          }
        }
        self.alloc(Ty::Dict {
          key: Box::new(collections::element_of(key_tys)),
          value: Box::new(collections::element_of(value_tys)),
          entries,
          known,
        })
      }
      Expr::Subscript { object, index } => {
        let object_ty = self.read_only(*object);
        // A key whose value is not known picks nothing: what comes out is anything the
        // collection holds, which does not rest on what the key was declared to be.
        let outer = self.relied_on_declared.replace(false);
        let index_ty = self.infer_expr(*index);
        let index_relied = self.relied_on_declared.replace(outer);
        if index_relied && index_ty.undeclared().0.has_value() {
          self.relied_on_declared.set(true);
        }
        self.require_dunder(*object, "__getitem__");
        // `sys.modules[__name__]`: the module itself, where that is known.
        if self.is_sys_modules(*object)
          && let Some(module) = self.module_out_of_sys(*index, &index_ty)
        {
          return module;
        }
        if self.has_item_method(&object_ty, "__getitem__") == Some(false) {
          let message = format!("`{}` is not subscriptable", self.show(&object_ty));
          self.error(Rule::NotSubscriptable, message, module.span(id));
          return Ty::Error;
        }
        self.infer_subscript(&object_ty, &index_ty, module.span(id))
      }
      Expr::Slice {
        object,
        start,
        stop,
        step,
      } => self.infer_slice(id, *object, [*start, *stop, *step]),
      Expr::Binary { op, lhs, rhs } => {
        let (lhs_expr, rhs_expr) = (*lhs, *rhs);
        let lhs = self.infer_expr(lhs_expr);
        let rhs = self.infer_expr(rhs_expr);
        let (method, reflected) = ops::binary_methods(*op);
        if self.augmented != Some(id) && answers_for_its_own_kind(&rhs) {
          self.require_dunder(lhs_expr, method);
        }
        if matches!(lhs, Ty::Int(_) | Ty::Float(_) | Ty::Bool(_)) {
          self.require_dunder(rhs_expr, reflected);
        }
        match self.binary_dunder(*op, &lhs, &rhs) {
          Some(result) => result,
          None => {
            let literal = matches!(module.exprs[rhs_expr], Expr::Int(_) | Expr::Float(_));
            let outer = std::mem::replace(&mut self.literal_divisor, literal);
            let ty = self.infer_binary(*op, &lhs, &rhs, module.span(id));
            self.literal_divisor = outer;
            ty
          }
        }
      }
      Expr::Unary { op, operand } => {
        let operand_expr = *operand;
        // `not x` only asks whether `x` is true: an `obj.__dict__` there is only read.
        let operand = match op {
          UnaryOp::Not => self.read_only(operand_expr),
          _ => self.infer_expr(operand_expr),
        };
        let dunder = match op {
          UnaryOp::Not => None,
          UnaryOp::Neg => Some("__neg__"),
          UnaryOp::Pos => Some("__pos__"),
          UnaryOp::Invert => Some("__invert__"),
        };
        if let Some(dunder) = dunder {
          self.require_dunder(operand_expr, dunder);
        }
        match (op, dunder) {
          (UnaryOp::Not, _) => Ty::Bool(self.truthiness_of(&operand).map(|truth| !truth)),
          (_, Some(dunder)) => match self.call_dunder(&operand, dunder, Vec::new()) {
            Some(result) => result,
            None if ops::refuses_unary(*op, &self.load(&operand)) => {
              let symbol = match op {
                UnaryOp::Neg => "-",
                UnaryOp::Pos => "+",
                _ => "~",
              };
              let message = format!(
                "bad operand type for unary `{symbol}`: `{}`",
                self.show(&operand)
              );
              self.error(Rule::UnsupportedOperand, message, module.span(id));
              Ty::Error
            }
            None => ops::infer_unary(*op, &self.load(&operand)),
          },
          (_, None) => Ty::External,
        }
      }
      Expr::Compare { op, lhs, rhs } => {
        let (lhs_expr, rhs_expr) = (*lhs, *rhs);
        let lhs = self.infer_expr(lhs_expr);
        let rhs = self.infer_expr(rhs_expr);
        // Comparing containers compares what they hold.
        if !matches!(op, CompareOp::Is | CompareOp::IsNot) {
          self.contents_used_through(&lhs, COMPARING);
          self.contents_used_through(&rhs, COMPARING);
        }
        if let Some((method, reflected)) = ops::ordering_methods(*op) {
          if answers_for_its_own_kind(&rhs) {
            self.require_dunder(lhs_expr, method);
          }
          if answers_for_its_own_kind(&lhs) {
            self.require_dunder(rhs_expr, reflected);
          }
        }
        let by_equality = matches!(op, CompareOp::Eq | CompareOp::NotEq);
        // Neither side defines how it compares (6.10.1): objects and classes are equal only to
        // themselves, builtin values by value, as a membership test finds them.
        if by_equality
          && self.compares_by_default(&lhs)
          && self.compares_by_default(&rhs)
          && let Some(equal) = self.matches_member(&lhs, &rhs)
        {
          return Ty::Bool(Some(equal != (*op == CompareOp::NotEq)));
        }
        if let Some(result) = self.compare_dunder(*op, &lhs, &rhs) {
          // What a comparison method returns need not be a `bool`: peewee's columns give an
          // expression to put in a query.
          result
        } else if by_equality && (self.eq_is_hooked(&lhs) || self.eq_is_hooked(&rhs)) {
          // An `__eq__` that is not followed may give anything.
          Ty::External
        } else if !matches!(op, CompareOp::Is | CompareOp::IsNot)
          && (may_compare_as_it_likes(&self.load(&lhs))
            || may_compare_as_it_likes(&self.load(&rhs)))
        {
          // Something not known may have a comparison method that gives anything.
          Ty::External
        } else {
          // Not decided by what a value is only declared to be; see `truthiness_of`.
          let declared = self.scope.heap.is_declared(&lhs) || self.scope.heap.is_declared(&rhs);
          // Identity (6.10.3): whether they are the same object.
          if matches!(op, CompareOp::Is | CompareOp::IsNot)
            && !declared
            && let Some(same) = self.identical(&lhs, &rhs)
          {
            return Ty::Bool(Some(same != (*op == CompareOp::IsNot)));
          }
          let compared = ops::infer_compare(*op, &lhs, &rhs);
          if declared { Ty::Bool(None) } else { compared }
        }
      }
      Expr::Membership {
        negated,
        element,
        container,
      } => {
        let (element_expr, container_expr) = (*element, *container);
        let element = self.infer_expr(element_expr);
        // Asked whether it holds the element, the container is only read (6.10.2): an
        // `obj.__dict__` there is what the object holds, not handed anywhere.
        let container = self.read_only(container_expr);
        let module = self.module;
        if self.supports_membership(&container) == Some(false) {
          self.error(
            Rule::UnsupportedOperand,
            format!(
              "`in` cannot look through `{}`: it is not a container",
              self.show(&container)
            ),
            module.span(container_expr),
          );
          return Ty::Error;
        }
        // An iterator is gone through to find it (6.10.2): up to it, and to the end where it is
        // not there.
        if let Expr::Name(name) = &module.exprs[container_expr] {
          self.pass_unless_decided(name, container_expr);
        }
        // Only a string can be looked for in a string.
        if matches!(container, Ty::Str(_) | Ty::StrAround(_))
          && matches!(element, Ty::Int(_) | Ty::Float(_) | Ty::Bool(_) | Ty::None)
        {
          self.error(
            Rule::UnsupportedOperand,
            format!(
              "`in` a string looks for a string, not `{}`",
              self.show(&element)
            ),
            module.span(element_expr),
          );
          return Ty::Error;
        }
        self.require_dunder(container_expr, call::CONTAINS);
        // A string in a string, both known.
        if let (Ty::Str(Some(part)), Ty::Str(Some(whole))) = (&element, &container) {
          return Ty::Bool(Some(whole.contains(part.as_str()) != *negated));
        }
        // An object that is a dict: looked for in the dict it holds.
        let container = self.held_dict_for(&container, call::CONTAINS).unwrap_or(container);
        // A class's own `__contains__` is asked; otherwise each element is compared with
        // what is looked for.
        match self.call_dunder(&container, call::CONTAINS, vec![element.clone()]) {
          // The truth of what it gives.
          Some(answered) => Ty::Bool(self.truthiness_of(&answered).map(|found| found != *negated)),
          None => {
            // A dict, or its keys, compares what is looked for with its keys only.
            let keys = match &container {
              Ty::View(dict, ty::ViewOf::Keys) => self.load(dict),
              other => self.load(other),
            };
            // Each is compared for equality with what is looked for, which a dict or set hashes
            // first: their `__eq__` (and `__hash__`), not every method of everything they hold.
            if container.instance_class().is_some() {
              self.used_unseen(&container);
              self.used_through(&element, COMPARING);
            } else if let Ty::Dict { key, .. } = &keys {
              self.compared_through(key, EQUALITY);
              self.compared_through(&element, HASHING);
            } else if let Ty::Set(members) = &keys {
              self.compared_through(members, EQUALITY);
              self.compared_through(&element, HASHING);
            } else {
              self.compared_through(&keys.iter_element(), EQUALITY);
              self.compared_through(&element, EQUALITY);
            }
            // A key looked for in a dict followed key by key, or in its keys.
            let dict = match &container {
              Ty::View(dict, ty::ViewOf::Keys) => self.load(dict),
              other => self.load(other),
            };
            let found = collections::find(&dict, &element, &|key: &Ty| self.dict_key(key));
            // A string that is none of those a set of strings may hold.
            let absent_from_set = match (&dict, &element) {
              (Ty::Set(members), Ty::Str(Some(wanted))) => members
                .key_strings()
                .is_some_and(|names| !names.iter().any(|name| *name == *wanted)),
              _ => false,
            };
            match found {
              Some(collections::Found::Present(_)) => Ty::Bool(Some(!*negated)),
              Some(collections::Found::Absent) => Ty::Bool(Some(*negated)),
              _ if absent_from_set => Ty::Bool(Some(*negated)),
              // A module's names (`name in globals()`): what it has bound so far.
              _ if let (Ty::Namespace(module), Ty::Str(Some(wanted))) = (&dict, &element)
                && let Some(id) = self.index.module(module)
                && let Some(bound) = self.scope.module_binds(id, wanted) =>
              {
                Ty::Bool(Some(bound != *negated))
              }
              // Each item compared with what is looked for, where they are known (6.10.2);
              // without a `__contains__`, what going through the object gives.
              _ => {
                let known = match container.instance_class() {
                  Some(_) => self
                    .elements_through_methods(&container)
                    .and_then(|elements| self.absent_from(&elements, &element)),
                  None => self.contains_known(&container, &element),
                };
                Ty::Bool(known.map(|found| found != *negated))
              }
            }
          }
        }
      }
      Expr::BoolOp { op, lhs, rhs } => {
        // `and` evaluates its right side only when the left is truthy; `or` when it is falsy.
        let rhs_when = *op == BoolOp::And;
        let (lhs, rhs) = (*lhs, *rhs);
        let lhs_ty = self.infer_expr(lhs);
        match self.truth_of(lhs, &lhs_ty) {
          Some(truth) if truth == rhs_when => self.infer_expr(rhs),
          Some(_) => lhs_ty,
          // A collection that is falsy is empty.
          None if rhs_when => {
            let mut rhs_truth = None;
            let ty = self.infer_either(
              lhs,
              |this| {
                let ty = this.infer_expr(rhs);
                rhs_truth = this.truth_of(rhs, &ty);
                ty
              },
              // It is the same object, but one that is empty here and may not be elsewhere:
              // it is stood in for by an empty one that may be any of its kind.
              |this| match this.load(&lhs_ty) {
                held if lhs_ty.is_collection() => this.scope.heap.alloc_summary(held.emptied()),
                _ => this.falsy_part(&lhs_ty),
              },
            );
            // Falsy either way: the left side was, or the right side is.
            if rhs_truth == Some(false) {
              self.decided_truth = Some((id, false));
            }
            ty
          }
          None => {
            let mut rhs_truth = None;
            let ty = self.infer_either(
              lhs,
              // Only what may be truthy is given: a `None` on the left is passed over.
              |_| lhs_ty.part_that_may_be(true),
              |this| {
                let ty = this.infer_expr(rhs);
                rhs_truth = this.truth_of(rhs, &ty);
                ty
              },
            );
            if rhs_truth == Some(true) {
              self.decided_truth = Some((id, true));
            }
            ty
          }
        }
      }
      Expr::IfExp { test, body, orelse } => {
        let (test, body, orelse) = (*test, *body, *orelse);
        // What the test was worked out from is relied on only if it picks the branch: where it
        // does not, both are taken, and the value is whichever each gives.
        let outer = self.relied_on_declared.replace(false);
        let test_ty = self.read_only(test);
        let test_relied = self.relied_on_declared.replace(outer);
        let truth = self.truth_of(test, &test_ty);
        if truth.is_some() && test_relied {
          self.relied_on_declared.set(true);
        }
        match truth {
          Some(true) => self.infer_expr(body),
          Some(false) => self.infer_expr(orelse),
          None => self.infer_either(
            test,
            |this| this.infer_expr(body),
            |this| this.infer_expr(orelse),
          ),
        }
      }
      // `await f(x)`: a coroutine function of the project called there runs then, and what
      // it returns is what the `await` gives. Anything else awaited gives what is not known.
      Expr::Suspend(hir::SuspendKind::Await, Some(value))
        if matches!(
          &module.exprs[*value],
          Expr::Call { .. } | Expr::ForwardingCall { .. } | Expr::UnpackingCall { .. }
        ) =>
      {
        let outer_call = self.awaited_call.replace((self.current, *value));
        let outer_followed = std::mem::replace(&mut self.awaited_followed, false);
        let ty = self.infer_expr(*value);
        let followed = std::mem::replace(&mut self.awaited_followed, outer_followed);
        self.awaited_call = outer_call;
        match followed || ty == Ty::Never {
          true => ty,
          false => self.await_value(*value, ty, false),
        }
      }
      Expr::Suspend(hir::SuspendKind::Await, Some(value)) => {
        let ty = self.infer_expr(*value);
        self.await_value(*value, ty, false)
      }
      Expr::Suspend(kind, value) => {
        if let (hir::SuspendKind::YieldFrom, Some(value)) = (kind, value) {
          self.runs_through(*value);
        }
        let given = value.map(|value| self.infer_expr(value));
        let yielded = match kind {
          hir::SuspendKind::Yield => Some(given.unwrap_or(Ty::None)),
          // Everything the other one gives.
          hir::SuspendKind::YieldFrom => {
            Some(given.map_or(Ty::External, |ty| self.elements_of(&ty)))
          }
          hir::SuspendKind::Await => None,
        };
        if let (Some(yielded), Some(ctx)) = (yielded, self.fn_stack.last_mut()) {
          ctx.yields = Some(match &ctx.yields {
            Some(earlier) => earlier.join(&yielded),
            None => yielded,
          });
        }
        // What is sent back in is not followed.
        Ty::External
      }
      Expr::Lambda(def) => {
        // As for a `def`: the function keeps what its defaults give.
        let defaults = self.evaluate_defaults(&def.params);
        let function = self.infer_function_def(def);
        self.keep_defaults(&function, defaults);
        function
      }
      Expr::Comprehension(comprehension) => {
        let now = self.consumed_now.take() == Some(id);
        let into_dict = now && self.pairs_wanted.take() == Some(id);
        let stops_when = self
          .stops_when
          .take()
          .filter(|(handed, _)| now && *handed == id)
          .map(|(_, truthy)| truthy);
        if (now || comprehension.kind != hir::ComprehensionKind::Generator)
          && stops_when.is_none()
          && let Some(first) = comprehension.clauses.first()
        {
          self.runs_through(first.iter);
        }
        self.infer_comprehension(comprehension, now, into_dict, stops_when)
      }
      Expr::Named { target, value } => {
        let ty = self.infer_expr(*value);
        self.bind(target, ty.clone());
        ty
      }
      // Text known throughout, where each value put in it is a string, number, `bool` or
      // `None` whose `str` is known.
      Expr::FString(pieces) => {
        // Its text, as far as it is known: each piece written out, or put in from a string,
        // number, `bool` or `None` whose `str` is known, and what it starts and ends with
        // where some are not known.
        let mut text = Ty::Str(Some(String::new().into()));
        let add = |text: &mut Ty, piece: Option<&str>| {
          let piece = match piece {
            Some(piece) => Ty::Str(Some(piece.into())),
            None => Ty::Str(None),
          };
          *text = Ty::str_concat(text, &piece, ops::MAX_STRING_VALUE).unwrap_or(Ty::Str(None));
        };
        for piece in pieces {
          match piece {
            hir::FStringPiece::Text(written) => {
              add(&mut text, Some(written));
            }
            hir::FStringPiece::Value(value) => {
              let ty = self.infer_expr(*value);
              let shown = match self.load(&ty) {
                Ty::Str(Some(value)) => Some(value.to_string()),
                Ty::Int(Some(value)) => Some(value.to_string()),
                Ty::Bool(Some(true)) => Some("True".to_string()),
                Ty::Bool(Some(false)) => Some("False".to_string()),
                Ty::None => Some("None".to_string()),
                _ => None,
              };
              match shown {
                Some(shown) if !self.scope.heap.is_declared(&ty) => add(&mut text, Some(&shown)),
                _ => add(&mut text, None),
              }
              // Made a string, by `__format__`.
              self.used_unseen(&ty);
            }
            // Shown by its `repr` or `str`, then formatted by the spec (see `strings`).
            hir::FStringPiece::Spec {
              value,
              conversion,
              spec,
            } => {
              let ty = self.infer_expr(*value);
              let shown = self.piece(&ty).and_then(|piece| {
                let piece = match conversion {
                  Some('r') => super::infer::strings::Piece::Str(super::infer::strings::repr_of(&piece)?),
                  Some(_) => super::infer::strings::Piece::Str(super::infer::strings::str_of(&piece)),
                  None => piece,
                };
                Some(super::infer::strings::format_spec(&piece, spec))
              });
              match shown {
                Some(super::infer::strings::Folded::Text(shown)) => add(&mut text, Some(&shown)),
                Some(raised @ super::infer::strings::Folded::Raises { .. }) => {
                  let span = self.module.span(id);
                  self.folded(raised, span);
                  add(&mut text, None);
                }
                _ => add(&mut text, None),
              }
              self.used_unseen(&ty);
            }
            hir::FStringPiece::Formatted(parts) => {
              for part in parts {
                let ty = self.infer_expr(*part);
                self.used_unseen(&ty);
              }
              add(&mut text, None);
            }
          }
        }
        text
      }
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

  /// The type of `object.attr`, where `object` (already inferred as `object_ty`) is the
  /// expression the attribute is read from. Reading from a parameter constrains it.
  fn infer_attribute(&mut self, id: ExprId, object: ExprId, object_ty: &Ty, attr: &str) -> Ty {
    self.getattr_not_yet = None;
    // `cls.attr`, the class taken on trust: it may be one that inherits from it. A class method is
    // given that one.
    if let Some(held) = self.perhaps_inheriting(object_ty) {
      if !self.is_method_of_declared(held, attr) {
        return Ty::External;
      }
      return match self.infer_attribute(id, object, held, attr) {
        Ty::BoundMethod { receiver, function } if *receiver == *held => Ty::BoundMethod {
          receiver: Box::new(object_ty.clone()),
          function,
        },
        found => found,
      };
    }
    // A function's defaults read as a tuple not followed: they may be changed there.
    if matches!(attr, "__defaults__" | "__kwdefaults__" | "func_defaults") {
      self.defaults_read(object_ty);
    }
    // A method of a module's namespace, to be called later.
    if let Ty::Namespace(name) = object_ty {
      return self.namespace_attribute(name, attr);
    }
    // One of what it may be: as if read from that.
    if let Ty::Union(members) = object_ty
      && members.iter().any(|member| matches!(member, Ty::Namespace(_)))
    {
      for member in members {
        if let Ty::Namespace(name) = member {
          self.namespace_attribute(name, attr);
        }
      }
    }
    if let Ty::Module(module) = object_ty
      && let Some(target) = self.index.module(module)
    {
      self.ask_module_getattr(target, attr);
    }
    // Only read, an object's `__dict__` is what the object holds.
    if attr == "__dict__"
      && self.reading_dict == Some(id)
      && let Some(namespace) = self.object_dict(object_ty)
    {
      return namespace;
    }
    // A class's `__dict__` cannot be written through: what the class itself holds.
    let only_read = self.reading_dict == Some(id);
    if attr == "__dict__"
      && let Ty::Class { id, .. } = object_ty
      && let Some(namespace) = self.class_dict(*id, only_read)
    {
      return namespace;
    }
    // A class's name, as its class statement or `type(...)` gave it, unless something since
    // wrote one, or its metaclass answers for it.
    if attr == "__name__"
      && let Ty::Class { id, name } = object_ty
      && !self.classes[*id].replaced
      && !self.classes[*id].set_by_name
      && self.scope.class_attr(*id, "__name__").is_none()
      && self.classes[*id]
        .metaclass
        .is_none_or(|metaclass| self.class_attribute(metaclass, "__name__").is_none())
    {
      return Ty::Str(Some(name.clone()));
    }
    // Where a class was made, as Python put it in its namespace, unless something since wrote
    // one, or its metaclass answers for it.
    if attr == "__module__"
      && let Ty::Class { id, .. } = object_ty
      && !self.classes[*id].replaced
      && !self.classes[*id].set_by_name
      && !self.classes[*id].attrs.contains_key("__module__")
      && self.scope.class_attr(*id, "__module__").is_none()
      && self.classes[*id]
        .metaclass
        .is_none_or(|metaclass| self.class_attribute(metaclass, "__module__").is_none())
    {
      return self.classes[*id].dunder_module.clone();
    }
    // A class's `__mro__` and `__bases__`, as `type` made them, where they are known.
    if let Ty::Class { id, .. } = object_ty
      && let Some(classes) = match attr {
        "__mro__" => self.class_order(*id),
        "__bases__" => self.class_bases(*id),
        _ => None,
      }
    {
      return Ty::Tuple(classes);
    }
    // A module's `__dict__` is its namespace (5.4.4), as `vars(module)` is: what is written
    // through it, the module binds.
    if attr == "__dict__"
      && let Ty::Module(name) = object_ty
      && let Some(module) = self.index.module(name)
      && let Some(namespace) = self.namespace_of(module)
    {
      return namespace;
    }
    // A function's `__dict__` (`func_dict` on Python 2), the object itself, read through the
    // function or a method bound to it.
    if matches!(attr, "__dict__" | "func_dict")
      && let Some(dict) = Self::function_dict(object_ty)
    {
      return Ty::Ref(dict);
    }
    // The object's attributes can be changed through its `__dict__` without our seeing it.
    // So they can through its `__setattr__`, called later.
    if attr == "__dict__" || (attr == "__setattr__" && object_ty.instance_class().is_some()) {
      // Gone through or indexed, it is only read, whether or not what it holds is known.
      if self.reading_dict != Some(id) {
        self.note_given_unseen_names(object_ty);
      }
      self.escape_expr(object, object_ty);
      self.note_alias(object);
    }
    // A method of a list, set or dict read as a value (`add = items.append`): calling it later
    // changes the collection, unseen. Not a `defaultdict`'s `default_factory`, which is no
    // method.
    if attr != "__class__"
      && !(attr == "default_factory" && self.dict_class(object_ty).is_some())
      && matches!(
        self.load(object_ty),
        Ty::List(_, _) | Ty::Set(_) | Ty::Dict { .. }
      )
    {
      self.escape_expr(object, object_ty);
    }
    // A `__dunder__` read by name says nothing about the argument: every object has some of
    // them, `None` included, and the checker uses those names for what syntax requires.
    let constrained = match &self.module.exprs[object] {
      Expr::Name(name) if !is_dunder(attr) => self.scope.constrain_param(name, attr),
      _ => None,
    };
    // What the class has under this name may be a property, whose getter can hand out anything
    // the object holds. Not a value the class body only names (`version = sqlite_version`):
    // that was there already, not made for the class.
    if let Ty::Instance { class, attrs, .. } = self.load(object_ty)
      && attrs
        .get(attr)
        .is_none_or(|held| held.without_absent().is_some())
      && self.class_attribute(class, attr).is_some_and(Ty::says_nothing)
      && !self.plain_class_value(class, attr)
    {
      self.forget_held(object_ty);
    }
    if let Some(answered) = self.follow_read_hook(object_ty, attr, Some(self.module.span(id))) {
      return answered;
    }
    if let Some(answered) = self.read_from_each(object, object_ty, attr) {
      return answered;
    }
    self.run_read_hooks(object_ty, attr);
    // A module of the standard library its stub says has no such name. Not on a path only
    // Python 2 takes, whose standard library the stubs do not describe.
    let span = self.module.span(id);
    let py2_only = self
      .module
      .names
      .py2_only
      .iter()
      .any(|range| range.contains_range(span));
    if let Ty::Module(module) = object_ty
      && !py2_only
      && self.index.module(module).is_none()
      && !self.index.contains(module)
      && self.stdlib.lacks(module, attr)
      && !self.probed.contains(attr)
      && !self.assigned_not_on_self.contains(attr)
    {
      let message = format!("module `{module}` has no attribute `{attr}`");
      if self.stdlib.module_never_has(module, attr) && !self.given_unseen_stubs.contains(&**module) {
        self.error(Rule::MissingAttribute, message, span);
        return Ty::Error;
      }
      self.report(Diagnostic::new(Rule::MaybeMissingAttribute, message, span).with_types_note(STDLIB_NOTE));
      return Ty::External;
    }
    if let Some(answered) = self.report_stub_lacks(object_ty, attr, span) {
      return answered;
    }
    if let Some(answered) = self.report_tested_lacks(object, object_ty, attr, span) {
      return answered;
    }
    if !self.is_own_object(object) && self.report_declared_lacks(object_ty, attr, span) {
      return Ty::External;
    }
    let ty = match (constrained, self.property_getter(object_ty, attr)) {
      (Some(constrained), _) => constrained,
      (None, Some(getter)) => self.read_property(object_ty, attr, &getter),
      (None, None) if let Some(getter) = self.cached_getter(object_ty, attr) => {
        self.read_cached(object_ty, attr, &getter)
      }
      // `super(C, obj).attr`, a property of a class after `C`: its getter, run with `obj`.
      (None, None) if let Some((receiver, getter)) = self.super_property_getter(object_ty, attr) => {
        self.read_property(&receiver, attr, &getter)
      }
      (None, None) => self.attribute_ty(object_ty, attr, self.module.span(id)),
    };
    // What an object only declared to be of its class has is no word on what one made has. Nor
    // is what is no longer known of one: see `TyCheck::given_unseen_names`.
    if self.call_depth > 0
      && ty != Ty::Error
      && self.is_own_object(object)
      && (!self.scope.heap.is_declared(object_ty) || self.scope.heap.kept_after_handed_on(object_ty))
      && !self.only_forgotten(object_ty, attr)
    {
      self.answered_on_self.insert((self.current, span.end()));
    }
    // `None` has no attribute but the ones every object has: had it been `None`, this path
    // would have ended here.
    if let Expr::Name(name) = &self.module.exprs[object]
      && !is_dunder(attr)
    {
      self.narrow_none(name, false);
    }
    self.forgotten_truth = if self.scope.is_forgetting() {
      self
        .class_value_truth(object_ty, attr)
        .map(|truth| (id, truth))
    } else {
      None
    };
    ty
  }

  /// Whether what `object` gets from its class under `attr` is truthy, when the object has
  /// nothing of its own under the name, the class and those it inherits from are the
  /// project's and have not been changed, and the value says. In a definition the value is
  /// forgotten; this is what it is now.
  fn class_value_truth(&self, object: &Ty, attr: &str) -> Option<bool> {
    let Ty::Instance {
      class,
      attrs,
      partial: false,
      ..
    } = self.load(object)
    else {
      return None;
    };
    if attrs.contains_key(attr) || is_dunder(attr) || !self.reads_plainly(class) {
      return None;
    }
    let unchanged = self.classes[class].mro.iter().all(|id| {
      let info = &self.classes[*id];
      !info.outside && !info.replaced && !info.handed_on && info.patches == 0
    });
    if !unchanged {
      return None;
    }
    match self.class_attribute(class, attr)? {
      Ty::Function { .. } | Ty::Class { .. } | Ty::Descriptor(..) | Ty::Ref(_) => None,
      value => value.truthiness(),
    }
  }

  /// `class.attr` answered by `__get__` of a descriptor the class holds under the name (an
  /// object of a class of the project's that has one), handed `None` and the class, as Python
  /// reads an attribute of a class: peewee's `classmethod_only`, and the accessors it gives a
  /// model for its fields. Not where the metaclass has something under the name, which may
  /// come first, nor for one it reads attributes of classes through.
  fn follow_class_read_hook(&mut self, class: usize, name: &str, attr: &str) -> Option<Ty> {
    if is_dunder(attr) || self.classes[class].outside {
      return None;
    }
    if let Some(metaclass) = self.classes[class].metaclass
      && (self.class_attribute(metaclass, attr).is_some()
        || self.class_attribute(metaclass, "__getattribute__").is_some())
    {
      return None;
    }
    let owner = Ty::Class {
      id: class,
      name: name.into(),
    };
    let held = self.held_on_each_path(class, attr);
    if !held.iter().any(|held| self.binds_by_get(held).is_some()) {
      return None;
    }
    Some(self.on_path_of_each(held, |this, held| {
      let Some((descriptor, kind)) = this.binds_by_get(held) else {
        return match held {
          // Not there: the read raises.
          Ty::Absent => Ty::Never,
          held => this.class_value(&owner, held),
        };
      };
      let Some(Ty::Function { id: get, .. }) = this.class_attribute(kind, "__get__").cloned() else {
        return this.builtin_method_get(&Ty::Ref(descriptor), kind, &owner).unwrap_or(Ty::External);
      };
      this.call_get(get, vec![Ty::Ref(descriptor), Ty::None, owner.clone()])
    }))
  }

  /// What class `class` holds under `attr`, its own or inherited: each thing it may be, on a
  /// path of its own, with [`Ty::Absent`] for a path on which there is nothing.
  pub(super) fn held_on_each_path(&self, class: usize, attr: &str) -> Vec<Ty> {
    match self.class_attribute(class, attr) {
      Some(Ty::Union(members)) => members.to_vec(),
      Some(Ty::External) => self
        .inherited_on_some_paths(class, attr)
        .unwrap_or_else(|| vec![Ty::External]),
      Some(held) => vec![held.clone()],
      None => vec![Ty::Absent],
    }
  }

  /// Each thing read under `attr` on `class`, where a class in its order sets it on some paths
  /// only and one after it has it too: what the first sets, and on the other paths what the
  /// next has (3.3.2, 4.2.1), [`Ty::Absent`] where none does. `None` where that is not why
  /// the attribute is not known (see [`TyCheck::class_attribute_through`]).
  fn inherited_on_some_paths(&self, class: usize, attr: &str) -> Option<Vec<Ty>> {
    let info = &self.classes[class];
    let given_up = info.mro.iter().any(|base| {
      let base = &self.classes[*base];
      base.replaced || base.handed_on || base.set_by_name
    });
    if given_up || !self.given_by_name_seen.is_empty() || (info.outside && !info.plainly_outside) {
      return None;
    }
    let mut each = Vec::new();
    for (at, base) in info.trusted.iter().enumerate() {
      let Some((found, _)) = self.held_by_class(*base, attr) else {
        continue;
      };
      match found.without_absent() {
        Some(present) => each.push(present),
        None if at == 0 || each.is_empty() => return None,
        None => {
          each.push(found.clone());
          return Some(Self::each_of(each));
        }
      }
    }
    if each.len() < 2 {
      return None;
    }
    each.push(Ty::Absent);
    Some(Self::each_of(each))
  }

  fn each_of(held: Vec<Ty>) -> Vec<Ty> {
    match Ty::union(held) {
      Ty::Union(members) => members.into_vec(),
      one => vec![one],
    }
  }

  /// What class `class` itself holds under `attr` on this path, not what it inherits, and
  /// whether that was written since its body ran.
  fn held_by_class(&self, class: usize, attr: &str) -> Option<(&Ty, bool)> {
    // A function body writes it, and this body runs at a time not known: what it finds is
    // not known, or whether it finds anything.
    if self.scope.is_forgetting()
      && self.classes[class].written_in_bodies.iter().any(|name| name == attr)
    {
      return Some((&UNKNOWN.0, true));
    }
    let written = match self.classes[class].volatile.iter().any(|name| name == attr) {
      true => None,
      false => self.scope.class_attr(class, attr),
    };
    match written {
      // Taken out of the namespace the class was made from, on this path.
      Some(Ty::Never) => None,
      Some(written) => Some((written, true)),
      None => self.classes[class].attrs.get(attr).map(|found| (found, false)),
    }
  }

  /// Whether `held`, a value a class holds, is a descriptor of the project's that answers reads
  /// by a `__get__` that can be followed: its own, or that of the `classmethod` or
  /// `staticmethod` it is built on. The object, and its class.
  fn binds_by_get(&self, held: &Ty) -> Option<(ObjectRef, usize)> {
    let Ty::Ref(
      descriptor @ ObjectRef {
        kind: ObjectKind::Instance(kind),
        ..
      },
    ) = held
    else {
      return None;
    };
    let answers = self.reads_plainly(*kind)
      && !self.scope.heap.is_declared(held)
      && (self.classes[*kind].wraps_function.is_some()
        || matches!(self.class_attribute(*kind, "__get__"), Some(Ty::Function { .. })));
    answers.then_some((*descriptor, *kind))
  }

  /// Whether an object of class `kind`, a descriptor, is a data descriptor (3.3.2.3): its class
  /// defines `__set__` or `__delete__`.
  fn sets_too(&self, kind: usize) -> bool {
    ["__set__", "__delete__"]
      .iter()
      .any(|hook| self.class_attribute(kind, hook).is_some())
  }

  /// Whether reading `attr` from `object`, or from one of the objects it may be, may call the
  /// `__get__` of a descriptor of the project's that its class holds.
  pub(super) fn read_by_get(&self, object: &Ty, attr: &str) -> bool {
    match object {
      Ty::Union(members) => members.iter().any(|member| self.read_by_get(member, attr)),
      object => {
        let class = match object {
          Ty::Class { id, .. } => Some(*id),
          object => self.class_of(object),
        };
        class.is_some_and(|class| {
          let each = self.held_on_each_path(class, attr);
          let several = each.len() > 1;
          each
            .iter()
            .any(|held| self.binds_by_get(held).is_some() || several && is_property(held))
        })
      }
    }
  }

  /// Calls `get`, the `__get__` of a descriptor, with `args`. Where it is not followed it runs
  /// all the same, with what it is handed. Not where the budget has run out: nothing reached
  /// from there on is relied on (see [`TyCheck::with_budget`]).
  fn call_get(&mut self, get: usize, args: Vec<Ty>) -> Ty {
    self.call_value(get, args.clone()).unwrap_or_else(|| {
      if self.exhausted {
        return Ty::External;
      }
      self.run_unseen(get);
      for value in &args {
        self.escape(value);
      }
      Ty::External
    })
  }

  /// The read being done raises on this path, where others go on: the program as it is here is
  /// kept for what goes on from there, if anything does (see [`TyCheck::going_on_if_raised`]).
  fn note_raising_path(&mut self) {
    // A handler around it may start from here (8.4), and so may a `finally`.
    self.raise_here();
    if let Some((depth, paths)) = &mut self.raising_paths
      && *depth == self.fn_stack.len()
    {
      paths.push(self.scope.clone());
    }
  }

  /// `read`, which reads an attribute for something that goes on where the read raises
  /// `AttributeError`, as `hasattr` and `getattr` with a default do: the program after it is as
  /// it is on the paths that raised as well as on the others.
  pub(super) fn going_on_if_raised<T>(&mut self, read: impl FnOnce(&mut Self) -> T) -> T {
    let outer = self.raising_paths.replace((self.fn_stack.len(), Vec::new()));
    let given = read(self);
    let raised = std::mem::replace(&mut self.raising_paths, outer);
    for path in raised.into_iter().flat_map(|(_, paths)| paths) {
      self.scope.merge_as(path, Cause::Ordinary(self.depth()));
      self.scope.leave_conditions(self.depth());
    }
    given
  }

  /// `read` done for each of `held`, only one of which there is on any path: each on a path of
  /// its own, and those that come back joined. What they give; `Never` if none comes back.
  pub(super) fn on_path_of_each(
    &mut self,
    mut held: Vec<Ty>,
    mut read: impl FnMut(&mut Self, &Ty) -> Ty,
  ) -> Ty {
    if held.len() == 1 {
      return read(self, &held.remove(0));
    }
    let before = self.scope.clone();
    let mut joined: Option<(Ty, Scope)> = None;
    let mut stopped = false;
    for held in &held {
      self.scope = before.clone();
      let given = read(self, held);
      // What ran raised, which ends the statement on this path and not on the others.
      let ended = self.stopped.take().is_some();
      stopped |= ended;
      if given == Ty::Never || ended {
        self.note_raising_path();
        continue;
      }
      joined = Some(match joined.take() {
        None => (given, self.scope.clone()),
        Some((others, scope)) => {
          self.scope.merge_as(scope, Cause::Ordinary(self.depth()));
          self.scope.leave_conditions(self.depth());
          (Ty::union([others, given]), self.scope.clone())
        }
      });
    }
    let Some((given, scope)) = joined else {
      if stopped {
        self.stop_here();
      }
      return Ty::Never;
    };
    self.scope = scope;
    given
  }

  /// What reading `descriptor`, an object of class `kind` built on `classmethod` or
  /// `staticmethod` (see [`ClassInfo::wraps_function`]), through `owner` or an object of it
  /// gives, by the builtin's `__get__`: the function it holds bound to `owner`, or the function
  /// itself. `Unknown` where the function it holds is not known; `None` for any other object.
  pub(super) fn builtin_method_get(&self, descriptor: &Ty, kind: usize, owner: &Ty) -> Option<Ty> {
    let wraps = self.classes[kind].wraps_function?;
    let Ty::Instance { attrs, .. } = self.load(descriptor) else {
      return Some(Ty::External);
    };
    let Some(held) = attrs.get(HELD_FUNCTION).cloned() else {
      return Some(Ty::External);
    };
    Some(match wraps {
      DescriptorKind::Class => Ty::BoundMethod {
        receiver: Box::new(owner.clone()),
        function: Box::new(held),
      },
      _ => held,
    })
  }

  /// `object.attr` answered by a method of the project's that is followed: `__get__` of a
  /// descriptor the class holds under the name (an object of a class of the project's that
  /// has one), or `__getattr__` when neither the object nor its classes have the name. What
  /// the method returns, if it is followed; otherwise it runs unseen, as before.
  pub(super) fn follow_read_hook(
    &mut self,
    object_ty: &Ty,
    attr: &str,
    span: Option<TextRange>,
  ) -> Option<Ty> {
    if let Ty::Class { id, name } = object_ty {
      return self.follow_class_read_hook(*id, name, attr);
    }
    let class = self.class_of(object_ty)?;
    if is_dunder(attr) || !self.reads_plainly(class) {
      return None;
    }
    let name = self.class_name(class);
    let found = self.held_on_each_path(class, attr);
    // What the object holds under the name: there on every path, or on some only, where the
    // class answers on the others.
    let own = match self.load(object_ty) {
      Ty::Instance { attrs, partial, .. } => attrs
        .get(attr)
        .cloned()
        .or_else(|| (!partial).then_some(Ty::Absent)),
      _ => None,
    };
    let (own, held) = match own {
      Some(Ty::Absent) => (None, None),
      Some(held) => match held.without_absent() {
        Some(present) => (None, Some(present)),
        None => (Some(held), None),
      },
      // It may hold anything there, which comes after a data descriptor. After anything else
      // the class holds it comes first, and so may the read give anything: what the class
      // answers with runs unseen (see `run_read_hooks`).
      None if found
        .iter()
        .all(|found| self.binds_by_get(found).is_some_and(|(_, kind)| self.sets_too(kind))) =>
      {
        (None, None)
      }
      None => return None,
    };
    let several = found.len() > 1;
    if found
      .iter()
      .any(|found| self.binds_by_get(found).is_some() || several && is_property(found))
    {
      let owner = Ty::Class {
        id: class,
        name: name.into(),
      };
      return Some(self.on_path_of_each(found, |this, found| {
        this.read_through(object_ty, attr, found, &owner, own.as_ref(), held.as_ref())
      }));
    }
    let own = own.is_some();
    match self.class_attribute(class, attr).cloned() {
      // Not one `dict` has, on Python 3 or 2, for an object that is a dict: those are found
      // before `__getattr__` is asked.
      None if !own
        && !(self.classes[class].holds_dict
          && (self.dict_has(attr)
            || PY2_METHODS.contains(&("dict", attr)))) =>
      {
        let Some(Ty::Function { id: hook, .. }) =
          self.class_attribute(class, "__getattr__").cloned()
        else {
          return None;
        };
        let as_held = held.map(|held| (held, self.scope.clone()));
        let outer = self.raised.replace(Vec::new());
        let answered = self.call_value(hook, vec![object_ty.clone(), Ty::Str(Some(attr.into()))]);
        let raised = std::mem::replace(&mut self.raised, outer).unwrap_or_default();
        // It returns on no path, and each way out is `raise AttributeError`: the object has no
        // such attribute, as Python says by raising it.
        if let (Some(Ty::Never), Some(span)) = (&answered, span)
          && as_held.is_none()
          && !raised.is_empty()
          && raised.iter().all(|kind| *kind == Raised::AttributeError)
        {
          self.error(
            Rule::MissingAttribute,
            format!("`{name}` has no attribute `{attr}`"),
            span,
          );
          return Some(Ty::Error);
        }
        answered.map(|answered| self.or_held(as_held, answered))
      }
      _ => None,
    }
  }

  /// `object.attr`, on a path where the object's class, `owner`, holds `found` under the name
  /// ([`Ty::Absent`] for nothing), and the object itself holds `own`, or `held` on some paths
  /// only (3.3.2.3). A data descriptor answers first, then what the object holds, then what the
  /// class does: what `__get__` gives, for a descriptor. `Never` where the read raises.
  fn read_through(
    &mut self,
    object: &Ty,
    attr: &str,
    found: &Ty,
    owner: &Ty,
    own: Option<&Ty>,
    held: Option<&Ty>,
  ) -> Ty {
    if let Ty::Descriptor(DescriptorKind::Property(..), getter) = found {
      return self.read_property(object, attr, getter);
    }
    let binds = self.binds_by_get(found);
    // What the object has itself comes first, unless the descriptor also sets.
    let sets = binds.is_some_and(|(_, kind)| self.sets_too(kind));
    if let Some(own) = own
      && !sets
    {
      return own.clone();
    }
    let as_held = held
      .filter(|_| !sets)
      .map(|held| (held.clone(), self.scope.clone()));
    let got = match binds {
      Some((descriptor, kind)) => match self.class_attribute(kind, "__get__").cloned() {
        Some(Ty::Function { id: get, .. }) => self.or_getattr(object, attr, |this| {
          this.call_get(get, vec![Ty::Ref(descriptor), object.clone(), owner.clone()])
        }),
        _ => self
          .builtin_method_get(&Ty::Ref(descriptor), kind, owner)
          .unwrap_or(Ty::External),
      },
      None if *found == Ty::Absent => self.or_getattr(object, attr, |_| Ty::Never),
      None => self.class_value(object, found),
    };
    self.or_held(as_held, got)
  }

  /// What a read gives where the object holds something of its own under the name on some paths
  /// only, and its class answered with `got` on the others (3.3.2): `as_held` is what the object
  /// holds there and the program as it was before the class was asked, which is what it still is
  /// on the paths where it was not. `got` alone where the object holds nothing.
  fn or_held(&mut self, as_held: Option<(Ty, Scope)>, got: Ty) -> Ty {
    let Some((held, scope)) = as_held else {
      return got;
    };
    if got == Ty::Never {
      // The read raised where the class was asked: only the other paths go on.
      self.note_raising_path();
      self.scope = scope;
      return held;
    }
    self.scope.merge_as(scope, Cause::Ordinary(self.depth()));
    self.scope.leave_conditions(self.depth());
    Ty::union([held, got])
  }

  /// `object.attr`, where `object` may be one of several, and a descriptor of the project's
  /// answers for one of them: each is read on a path of its own. `None` for any other.
  pub(super) fn read_from_each(&mut self, object: ExprId, object_ty: &Ty, attr: &str) -> Option<Ty> {
    let Ty::Union(members) = object_ty else {
      return None;
    };
    let property = |member: &Ty| {
      self.class_of(member).is_some_and(|class| {
        self
          .held_on_each_path(class, attr)
          .iter()
          .any(is_property)
      })
    };
    if is_dunder(attr) || !(self.read_by_get(object_ty, attr) || members.iter().any(property)) {
      return None;
    }
    Some(self.on_path_of_each(members.to_vec(), |this, member| {
      let Some(Ty::Function { id: getter, .. }) = this.property_getter(member, attr) else {
        return this.read_named(object, member, attr);
      };
      // Followed as far as a short getter goes. A longer one may go down all that its object
      // holds, level by level (the resolvers of django's urls), for each object it may be:
      // it is run unseen, and what it gives is not known.
      let before = this.scope.clone();
      let (read, ran_out) =
        this.with_budget(GETTER_BUDGET, true, |this| this.read_named(object, member, attr));
      if !ran_out {
        return read;
      }
      this.scope = before;
      if !this.exhausted {
        this.run_unseen(getter);
        this.escape(member);
      }
      Ty::External
    }))
  }

  /// `object.attr = value`, where the object's class holds a data descriptor of the project's
  /// under `attr` and writes attributes as Python's rules say: the descriptor's `__set__` is
  /// called with the object and the value, and followed. Whether it was; if not, the write is
  /// handled as it was before.
  fn follow_write_hook(&mut self, object_ty: &Ty, attr: &str, value: &Ty) -> bool {
    self.follow_write_hook_as(object_ty, attr, value, false)
  }

  /// [`TyCheck::follow_write_hook`]; `past_setattr` for `object.__setattr__`, which assigns as
  /// the default does whatever `__setattr__` the class has.
  fn follow_write_hook_as(&mut self, object_ty: &Ty, attr: &str, value: &Ty, past_setattr: bool) -> bool {
    let Some(class) = object_ty.instance_class() else {
      return false;
    };
    if is_dunder(attr) || (self.classes[class].writes_hooked && !past_setattr) || !self.reads_plainly(class) {
      return false;
    }
    let found = self.held_on_each_path(class, attr);
    let setter = |this: &Self, found: &Ty| -> Option<(Ty, usize)> {
      let Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(kind),
        ..
      }) = found
      else {
        return None;
      };
      if !this.reads_plainly(*kind) || this.classes[*kind].writes_hooked {
        return None;
      }
      match this.class_attribute(*kind, "__set__") {
        Some(Ty::Function { id, .. }) => Some((found.clone(), *id)),
        _ => None,
      }
    };
    if !found.iter().any(|found| setter(self, found).is_some()) {
      return false;
    }
    let one = found.len() == 1;
    let mut followed = true;
    let returned = self.on_path_of_each(found, |this, found| {
      let Some((descriptor, set)) = setter(this, found) else {
        // Nothing the class holds takes it on this path: it goes on the object, unless what
        // the class holds is not known.
        match found {
          Ty::External | Ty::Descriptor(DescriptorKind::Property(..), _) => {
            this.escape(object_ty);
            this.escape(value);
          }
          _ => this.write_attribute(object_ty, attr, value, true),
        }
        return Ty::None;
      };
      let args = vec![descriptor.clone(), object_ty.clone(), value.clone()];
      if let Some(returned) = this.call_value(set, args) {
        return returned;
      }
      this.run_unseen(set);
      this.escape(&descriptor);
      if one {
        followed = false;
      } else {
        this.escape(object_ty);
        this.escape(value);
      }
      Ty::None
    });
    self.stop_unless_returned(&returned);
    followed
  }

  /// Whether reading an attribute of an object of `class` goes as Python's rules say, as far
  /// as the checker can see: no `__getattribute__`, nothing outside the project it is built
  /// from, and no class of it changed in a way that was not followed.
  fn reads_plainly(&self, class: usize) -> bool {
    let info = &self.classes[class];
    !info.outside
      && !info.reads_hooked
      && info.mro.iter().all(|base| {
        let base = &self.classes[*base];
        !base.replaced && !base.handed_on && !base.changed_in_project
      })
  }

  /// Runs, unseen, the methods of the class that reading `attr` from `object_ty` runs:
  /// `__getattribute__` always, `__getattr__` when the attribute is not found the usual way,
  /// and `__get__` of what the class holds under the name.
  pub(super) fn run_read_hooks(&mut self, object_ty: &Ty, attr: &str) {
    if let Ty::Union(members) = object_ty {
      for member in members {
        self.run_read_hooks(member, attr);
      }
      return;
    }
    if let Some(class) = self.class_of(object_ty) {
      let found = self.has_attribute(object_ty, attr) == Some(true);
      // Each descriptor the class may hold there. What the object certainly holds itself comes
      // first, unless the descriptor also sets: its `__get__` does not run.
      let descriptors: Vec<usize> = self
        .held_on_each_path(class, attr)
        .iter()
        .filter_map(Ty::instance_class)
        .filter(|held| !(self.holds_own(object_ty, attr) && self.certainly_not_data_descriptor(*held)))
        .collect();
      let mut hooks = Vec::new();
      for (owner, hook) in [
        (Some(class), "__getattribute__"),
        ((!found).then_some(class), "__getattr__"),
      ]
      .into_iter()
      .chain(descriptors.iter().map(|held| (Some(*held), "__get__")))
      {
        if let Some(owner) = owner
          && let Some(Ty::Function { id, .. }) = self.class_attribute(owner, hook)
        {
          hooks.push(*id);
        }
      }
      // It is given the object, and may change it.
      if !hooks.is_empty() {
        for object in self.scope.heap.reachable(object_ty) {
          self.scope.heap.forget(object);
        }
      }
      for hook in hooks {
        self.run_unseen(hook);
      }
    }
  }

  /// What class `class` holds under `attr` is not known on every path from here on, and it may
  /// hold something there where it held nothing: a new attribute hides whatever a base class
  /// has under the name. Writing `cls.attr` adds that one name to the class's namespace
  /// (3.3.2): the class may not have it, and has every other name, `__getattr__` among them,
  /// as it did.
  pub(super) fn class_attr_unknown(&mut self, class: usize, attr: &str) {
    let info = &mut self.classes[class];
    info.attrs_given_up += 1;
    match info.attrs.get_mut(attr) {
      Some(existing) => *existing = Ty::External,
      None => {
        info.attrs.insert(attr.to_string(), Ty::union([Ty::External, Ty::Absent]));
      }
    }
  }

  /// What class `class` holds under `attr` is not known on this path: a call that may have
  /// written it was not followed.
  pub(super) fn class_attr_unknown_here(&mut self, class: usize, attr: &str) {
    if attr == GIVEN_FROM {
      self.given_from_ever.insert(class, Ty::External);
    }
    let before = self.own_class_attribute(class, attr);
    self.scope.note_class_attr_before(class, attr, before);
    self.scope.set_class_attr(class, attr, Ty::External);
  }

  /// [`TyCheck::class_attr_unknown_here`], where what may have written it is a module's run
  /// that is known, done again by an import. The names it gives the class values under are
  /// then taken from where that run took them.
  pub(super) fn class_attr_written_again(&mut self, class: usize, attr: &str) {
    match self.given_from_ever.get(&class).cloned() {
      Some(from) if attr == GIVEN_FROM => {
        let before = self.own_class_attribute(class, attr);
        self.scope.note_class_attr_before(class, attr, before);
        self.scope.set_class_attr(class, attr, from);
      }
      _ => self.class_attr_unknown_here(class, attr),
    }
  }

  /// The attribute `attr` that `class` defines or inherits: the first one found along its
  /// method resolution order.
  pub(super) fn class_attribute(&self, class: usize, attr: &str) -> Option<&Ty> {
    // What is found in a body gone through as it is declared is not proven anyway.
    self.class_attribute_through(class, attr, self.as_declared)
  }

  /// What class `class` itself holds under `attr` on this path, not what it inherits: what was
  /// written on it, or else what its body gave it. What a path that writes it is joined with
  /// where another does not (see [`crate::scope::Scope::note_class_attr_before`]).
  pub(super) fn own_class_attribute(&self, class: usize, attr: &str) -> Option<Ty> {
    match self.scope.class_attr(class, attr) {
      Some(Ty::Never) => None,
      Some(written) => Some(written.clone()),
      None => self.classes[class].attrs.get(attr).cloned(),
    }
  }

  /// [`TyCheck::class_attribute`], taking what the classes define to be there still when
  /// code that is not followed has had hold of them, if `as_written`: it rarely replaces
  /// what they define.
  pub(super) fn class_attribute_through(
    &self,
    class: usize,
    attr: &str,
    as_written: bool,
  ) -> Option<&Ty> {
    let info = &self.classes[class];
    // Whatever is inferred from the answer depends on these classes staying as they are.
    self.consulted.borrow_mut().extend(&info.mro);
    if info.mro.iter().any(|base| {
      let base = &self.classes[*base];
      base.replaced || (base.handed_on && !as_written)
    }) {
      return Some(&*UNKNOWN);
    }
    // Which `Generic` has on Python 3.8 to 3.11.
    if attr == "_is_protocol" && info.mro.iter().any(|base| self.lists_generic(*base)) {
      return Some(&*UNKNOWN);
    }
    // Given attributes under names not known: whatever is found, or not, may be otherwise.
    let by_name = info.mro.iter().any(|base| self.classes[*base].set_by_name);
    if by_name {
      self.relied_on_unseen.set(Some(SET_BY_NAME_NOTE));
    }
    let own = |class: usize| self.held_by_class(class, attr);
    // Given values under names it did not have (see `GIVEN_BY_NAME`): where in the order
    // attributes are found in.
    let pooled: Vec<usize> = match self.given_by_name_seen.is_empty() {
      true => Vec::new(),
      false => info
      .trusted
      .iter()
      .enumerate()
      .filter(|(_, class)| self.given_by_name(**class).is_some())
      .map(|(at, _)| at)
      .collect(),
    };
    let Some((at, (found, written))) = info
      .trusted
      .iter()
      .enumerate()
      .find_map(|(at, class)| Some((at, own(*class)?)))
    else {
      // Not there as defined: one of those values, unless every class has the name, or its
      // metaclass does, so that it was not a name the class did not have.
      return match pooled.as_slice() {
        [] => None,
        _ if self.every_class_has(attr) || self.metaclass_attribute(class, attr).is_some() => None,
        [one] if self.given_may_be(info.trusted[*one], attr) => self.given_by_name(info.trusted[*one]),
        [_] => None,
        _ => Some(&*UNKNOWN),
      };
    };
    // Found below a class given values by name, written there since it was made: one of those
    // values may hide it.
    if written && pooled.iter().any(|pool| *pool < at) {
      return Some(&*UNKNOWN);
    }
    // Set on the class on some paths only: elsewhere what it inherits, as that is when read,
    // which is not kept with it.
    if found.without_absent().is_some()
      && info.trusted[at + 1..]
        .iter()
        .any(|class| own(*class).is_some())
    {
      return Some(&*UNKNOWN);
    }
    match found {
      Ty::Function { .. } | Ty::Class { .. } | Ty::Descriptor(..) => Some(found),
      // From outside, a class's metaclass may answer first. `type`'s own data descriptors are
      // known, and a metaclass of the project whose only base from outside is `type` has
      // nothing else in their place.
      _ if info.outside
        && !(info.metatype && !TYPE_DESCRIPTORS.contains(&attr))
        && !info.plainly_outside =>
      {
        Some(&*UNKNOWN)
      }
      // A value its body wrote is what was most likely put in its place by name (peewee's
      // fields, replaced by what reads them); one written by name since, not.
      _ if by_name && !written => Some(&*UNKNOWN),
      _ => Some(found),
    }
    .map(|found| match found {
      // Nor, though it is a method, one the metaclass's own code names: it may well be what
      // it puts in its place (`namespace["render"] = ...`).
      Ty::Function { .. } if by_name && !written && self.named_by_metaclass(class, attr) => {
        &UNKNOWN
      }
      found => found,
    })
  }

  /// What class `class` itself was given under names not known (see [`GIVEN_BY_NAME`]): on this
  /// path, or, once the module that made it has run, kept with the class.
  pub(super) fn given_by_name(&self, class: usize) -> Option<&Ty> {
    if !self.given_by_name_seen.contains(&class) {
      return None;
    }
    self
      .scope
      .class_attr(class, GIVEN_BY_NAME)
      .or_else(|| self.classes[class].attrs.get(GIVEN_BY_NAME))
  }

  /// Whether what class `class` was given under names not known may be under `attr`: those
  /// names were not all taken from classes of the standard library that do not define it (see
  /// [`GIVEN_FROM`]).
  fn given_may_be(&self, class: usize, attr: &str) -> bool {
    let from = self
      .scope
      .class_attr(class, GIVEN_FROM)
      .or_else(|| self.classes[class].attrs.get(GIVEN_FROM));
    let Some(from) = from else {
      return true;
    };
    let members = match from {
      Ty::Union(members) => &members[..],
      one => std::slice::from_ref(one),
    };
    members.iter().any(|member| match member {
      Ty::Absent => false,
      Ty::Stub(stub) => match &*self.stdlib.get(stub.id) {
        crate::stubs::StubItem::Class { source, class, .. } => !matches!(
          self.stdlib.instance_member(source, class, attr),
          crate::stubs::InstanceMember::Missing
        ),
        _ => true,
      },
      _ => true,
    })
  }

  /// Whether `attr` is an attribute every class has, from `object` or `type`, as their stubs
  /// declare them: never a name a class does not have.
  fn every_class_has(&self, attr: &str) -> bool {
    ["object", "type"].iter().any(|name| {
      let Some(class) = self.stdlib.class_named("builtins", name) else {
        return false;
      };
      let Ty::Stub(stub) = self.stdlib.value(class) else {
        return false;
      };
      let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
        return false;
      };
      !matches!(
        self.stdlib.instance_member(source, class, attr),
        crate::stubs::InstanceMember::Missing
      )
    })
  }

  /// Whether what objects of `class` get from it under `attr` is a value the body of the class
  /// that defines it only names (see [`ClassInfo::plain_values`]), and nothing has changed
  /// that class, or any `class` inherits from, since.
  fn plain_class_value(&self, class: usize, attr: &str) -> bool {
    let info = &self.classes[class];
    let unchanged = !info.outside
      && info.mro.iter().all(|base| {
        let base = &self.classes[*base];
        !base.replaced && !base.handed_on && !base.changed_in_project && !base.set_by_name
      });
    let owner = info
      .trusted
      .iter()
      .find(|owner| self.classes[**owner].attrs.contains_key(attr));
    unchanged
      && owner.is_some_and(|owner| {
        let owner = &self.classes[*owner];
        owner.plain_values.iter().any(|name| name == attr)
          && !owner.impure_writes.iter().any(|name| name == attr)
      })
  }

  /// Whether `class` may have attributes that are not known: it or a class it inherits from
  /// has a base outside the project, or has been changed in a way that was not followed.
  pub(super) fn is_opaque(&self, class: usize) -> bool {
    let info = &self.classes[class];
    info.opaque
      || info
        .mro
        .iter()
        .any(|base| self.classes[*base].opaque || self.classes[*base].getattr_hooked)
  }

  /// What `attr` of `object`, an object of `class`, is where no class of the project it inherits
  /// from defines it, and one of the standard library's that a class statement lists does: that
  /// class's method, as its stub declares it, bound to the object. A name is looked for along
  /// the class's method resolution order (3.3.3.4), whose classes of the project come first here.
  /// `None` unless every base of each class is known, and none of them has been changed or
  /// answers attribute reads itself.
  fn library_method(&self, object: &Ty, class: usize, attr: &str) -> Option<Ty> {
    let mut listed = Vec::new();
    for base in &self.classes[class].mro {
      let info = &self.classes[*base];
      if info.replaced || info.set_by_name || info.getattr_hooked || info.reads_hooked {
        return None;
      }
      listed.extend(info.library_bases.as_ref()?.iter().copied());
    }
    // The first that has it; one whose own bases are not all known may have it too.
    let mut found = None;
    for id in listed {
      if self.stdlib.class_defines(id, attr)? {
        found = Some(id);
        break;
      }
    }
    let crate::stubs::StubItem::Class { source, class: stub_class, .. } = &*self.stdlib.get(found?) else {
      return None;
    };
    match self.stdlib.instance_member_at(source, stub_class, attr).0 {
      crate::stubs::InstanceMember::Method(crate::stubs::StubItem::Function {
        name,
        source,
        signatures,
        skips_first,
        ..
      }) => Some(self.stdlib.value(crate::stubs::StubItem::Function {
        name,
        source,
        signatures,
        skips_first,
        bindings: Vec::new(),
        receiver: Some(object.clone()),
      })),
      _ => None,
    }
  }

  /// Whether the class may inherit from classes not seen: it or a base is opaque for a reason
  /// other than answering for attributes it does not have.
  pub(super) fn bases_hidden(&self, class: usize) -> bool {
    let info = &self.classes[class];
    info.opaque || info.mro.iter().any(|base| self.classes[*base].opaque)
  }

  /// Records that what is being inferred depends on `classes` staying as they are.
  pub(super) fn note_consulted(&self, classes: &[usize]) {
    self.consulted.borrow_mut().extend(classes);
  }

  /// The names of the current module that may hold something else by the time a body
  /// defined now runs: those bound more than once, by its own statements or by a star import
  /// and one of them (`from peewee import *` then `class Node(Base)`).
  /// The objects the current module's [`TyCheck::unchanged_collections`] hold, where they hold
  /// only values: a function body sees them as they are, since nothing can have changed them by
  /// the time it runs.
  pub(super) fn unchanged_here(&self) -> Vec<crate::ty::ObjId> {
    let mut kept = Vec::new();
    for name in &self.unchanged_collections[self.current] {
      if self.star_shadowed[self.current].contains(name) {
        continue;
      }
      if let Some(Ty::Ref(object)) = self.scope.module_variable(self.current, name)
        && !self.scope.heap.is_summary(*object)
        && !self.scope.heap.hides_values(*object)
        && !self.scope.heap.contents(*object).holds_objects()
      {
        kept.push(object.id);
      }
    }
    kept
  }

  /// Naming and binding (4.2.2): a body looks a global name up when it runs, and before the
  /// module binds it the lookup raises `NameError`. A table the module binds once, after this
  /// definition, to a display of literals, which nothing binds again, sets from outside or
  /// changes, is then that display whenever the body reads it, whatever ran in between: the body
  /// is checked with it bound so.
  fn bind_tables_bound_later(&mut self) {
    // Given names by a name not known, in code followed (`setattr(module, name, value)` on a
    // module handed to a function): any of them may be another value.
    if self.modules_given_unseen.contains(&self.current) {
      return;
    }
    let module = self.module;
    let later: Vec<(String, ExprId)> = self.unchanged_collections[self.current]
      .iter()
      .filter(|name| {
        self.steady_names[self.current].contains(*name)
          && !self.star_shadowed[self.current].contains(*name)
          && self.scope.module_variable(self.current, name).is_none()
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

  pub(super) fn rebound_here(&self) -> Vec<String> {
    let mut names = self.module.rebound_names.clone();
    names.extend(self.star_shadowed[self.current].iter().cloned());
    names
  }

  /// Records that `class` was changed after it was created.
  /// Class `class` is about to be changed in a way a definition check does not keep: what it
  /// is now, to be put back when the check is over (see [`TyCheck::undo_log`]).
  pub(super) fn undo_mark_class(&mut self, class: usize) {
    let Some(&mark) = self.undo_marks.last() else {
      return;
    };
    let saved = self.undo_log[mark..]
      .iter()
      .any(|undo| matches!(undo, Undo::Class { id, .. } if *id == class));
    if saved {
      return;
    }
    let info = &self.classes[class];
    self.undo_log.push(Undo::Class {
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
  /// undone after (see `undo_log`). Not released there, then.
  pub(super) fn released_outside_check(&self, id: usize) -> bool {
    if self.checked_marks.is_empty() {
      return false;
    }
    let info = &self.functions[id];
    info.home_is_module || !self.checked_activations.contains(&info.home)
  }

  /// Function `id` is about to be released where a definition is checked: see
  /// [`TyCheck::undo_mark_class`].
  pub(super) fn undo_mark_function(&mut self, id: usize) {
    let Some(&mark) = self.undo_marks.last() else {
      return;
    };
    let saved = self.undo_log[mark..]
      .iter()
      .any(|undo| matches!(undo, Undo::Function { id: saved, .. } if *saved == id));
    if !saved {
      let released = self.functions[id].released;
      self.undo_log.push(Undo::Function { id, released });
    }
  }

  /// Something is about to be added to a list a definition check does not keep: see
  /// [`TyCheck::undo_mark_class`].
  pub(super) fn undo_mark_added(&mut self, undo_released_after_import: Option<usize>, unrun: Option<usize>) {
    if self.undo_marks.is_empty() {
      return;
    }
    if let Some(id) = undo_released_after_import {
      self.undo_log.push(Undo::ReleasedAfterImport(id));
    }
    if let Some(id) = unrun {
      self.undo_log.push(Undo::ImportedUnrun(id));
    }
  }

  /// The definition check that began at the last mark is over: the classes and functions it
  /// changed are put back as they were, in reverse order (see [`TyCheck::undo_log`]).
  fn undo_definition(&mut self) {
    if let Some(mark) = self.checked_marks.pop() {
      self.checked_activations.truncate(mark);
    }
    let Some(mark) = self.undo_marks.pop() else {
      return;
    };
    let undone: Vec<Undo> = self.undo_log.drain(mark..).collect();
    if !undone.is_empty() {
      self.world_epoch += 1;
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
          self.imported_unrun.remove(&id);
        }
      }
    }
  }

  fn patch_class(&mut self, class: usize) {
    self.undo_mark_class(class);
    self.classes[class].patches += 1;
    self.world_epoch += 1;
  }

  /// `target: T`, in a class body or on `self` in a method: instances of the class are
  /// declared to have the attribute.
  pub(super) fn declare_attribute(&mut self, target: &AssignTarget, annotation: &Annotation) {
    let (class, attr) = match target {
      AssignTarget::Name(name) if self.scope.in_class_body() => {
        (self.class_stack.last().copied(), name)
      }
      AssignTarget::Attribute { object, attr } => {
        let method = self.fn_stack.last().and_then(|ctx| ctx.func);
        let class = method.and_then(|method| {
          let first = self.def(method).params.first()?;
          let on_self =
            matches!(&self.module.exprs[*object], Expr::Name(name) if *name == first.name);
          self.functions[method].class.filter(|_| on_self)
        });
        (class, attr)
      }
      _ => return,
    };
    // A bare `Final` or `ClassVar` declares no type: the value assigned gives it (PEP 591).
    let bare = match annotation {
      Annotation::Name(name) | Annotation::Qualified(name) => matches!(hir::last(name), "Final" | "ClassVar"),
      _ => false,
    };
    if let Some(class) = class
      && !bare
    {
      let declared = (self.current, annotation.clone());
      match target {
        AssignTarget::Name(_) => self.classes[class].declared_in_body.insert(attr.clone()),
        _ => self.classes[class].declared_in_body.remove(attr),
      };
      self.classes[class].declared.insert(attr.clone(), declared);
    }
  }

  /// `*args` and `**kwargs` of `def`, checked on its own. `**kwargs`: a new dict of the keyword arguments no other
  /// parameter takes (8.7), whose keys are strings and whose entries are not known. Nothing else
  /// holds it when the body starts.
  fn fresh_star_params(&mut self, def: &FunctionDef, frame: &mut Frame) {
    // `*args` is a tuple of the excess positional arguments (8.7), however many there are.
    if let Some(vararg) = &def.vararg {
      frame.vars.insert(vararg.as_str().into(), Ty::TupleOf(Box::new(Ty::External)));
    }
    if let Some(kwarg) = &def.kwarg {
      let mapping = self.scope.heap.alloc(Ty::dict(Ty::Str(None), Ty::External));
      frame.vars.insert(kwarg.as_str().into(), mapping);
    }
  }

  /// A value that an annotation says is of type `ty`, taken on trust: put in the store, with
  /// each instance in it given the attributes its class declares.
  ///
  /// A class may declare an attribute of its own type (`next: "Node"`), so what is inside an
  /// object is gone into a few levels only, and past them left for whoever reads it to find
  /// unknown. Classes that declare many attributes of one another's types multiply at each level,
  /// so it is also only as many levels as make a value of no more than [`MAX_TYPE_SIZE`]: whole
  /// levels, so that what is known does not depend on the order attributes are declared in. The
  /// first, what the object itself is declared to have, is always there.
  pub(super) fn declared_value(&mut self, ty: &Ty) -> Ty {
    const MAX_DEPTH: usize = 3;
    let levels = (2..=MAX_DEPTH)
      .rev()
      .find(|levels| self.declared_fits(ty, 0, *levels, &mut { MAX_TYPE_SIZE }))
      .unwrap_or(1);
    self.declared_value_at(ty, 0, levels)
  }

  /// Whether what [`TyCheck::declared_value_at`] makes of `ty` is of no more than `left` types,
  /// from which each is taken.
  fn declared_fits(&self, ty: &Ty, depth: usize, levels: usize, left: &mut usize) -> bool {
    let Some(rest) = left.checked_sub(1) else {
      return false;
    };
    *left = rest;
    match ty {
      Ty::Instance { class, .. } => {
        depth >= levels
          || self
            .attributes_declared_now(*class)
            .iter()
            .filter(|(attr, _)| self.declares_inside(attr, depth))
            .all(|(_, attr_ty)| self.declared_fits(attr_ty, depth + 1, levels, left))
      }
      Ty::Union(members) => members.iter().all(|member| self.declared_fits(member, depth, levels, left)),
      Ty::List(element, _) | Ty::Set(element) => self.declared_fits(element, depth + 1, levels, left),
      Ty::Dict { key, value, .. } => {
        self.declared_fits(key, depth + 1, levels, left) && self.declared_fits(value, depth + 1, levels, left)
      }
      Ty::Tuple(items) => items.iter().all(|item| self.declared_fits(item, depth + 1, levels, left)),
      _ => true,
    }
  }

  /// Whether an object `depth` levels inside a declared value is given `attr`, which its class
  /// declares. What an object inside a parameter has, only where this module reads it: all of it,
  /// three deep, is most of the work for a class that declares many.
  fn declares_inside(&self, attr: &str, depth: usize) -> bool {
    depth == 0 || !self.as_declared || self.reads_attribute(attr)
  }

  /// Whether the module being checked reads `attr` from anything, as written.
  fn reads_attribute(&self, attr: &str) -> bool {
    self.attributes_read[self.current]
      .get_or_init(|| {
        let exprs = self.module.exprs.iter();
        exprs
          .filter_map(|(_, expr)| match expr {
            Expr::Attribute { attr, .. } => Some(attr.clone()),
            _ => None,
          })
          .collect()
      })
      .contains(attr)
  }

  /// [`TyCheck::declared_value`], `depth` levels inside it, of the `levels` that are gone into.
  fn declared_value_at(&mut self, ty: &Ty, depth: usize, levels: usize) -> Ty {
    match ty {
      Ty::Instance {
        class,
        name,
        attrs,
        partial,
      } => {
        let mut attrs = attrs.clone();
        if depth < levels {
          for (attr, attr_ty) in self.attributes_declared(*class).iter() {
            if self.declares_inside(attr, depth) {
              if self.attributes_made.borrow().contains(&(*class, attr.clone())) {
                self.held_made.set(true);
              }
              attrs.insert(attr.clone(), self.declared_value_at(attr_ty, depth + 1, levels));
            }
          }
        }
        self.scope.heap.attach_declared(&Ty::Instance {
          class: *class,
          name: name.clone(),
          attrs,
          partial: *partial,
        })
      }
      Ty::Union(members) => Ty::Union(
        members
          .iter()
          .map(|member| self.declared_value_at(member, depth, levels))
          .collect(),
      ),
      Ty::List(element, _) => {
        let element = self.declared_value_at(element, depth + 1, levels);
        self
          .scope
          .heap
          .attach_declared(&Ty::List(Box::new(element), None))
      }
      Ty::Set(element) => {
        let element = self.declared_value_at(element, depth + 1, levels);
        self.scope.heap.attach_declared(&Ty::Set(Box::new(element)))
      }
      Ty::Dict { key, value, .. } => {
        let key = Box::new(self.declared_value_at(key, depth + 1, levels));
        let value = Box::new(self.declared_value_at(value, depth + 1, levels));
        let entries = None;
        self.scope.heap.attach_declared(&Ty::Dict {
          key,
          value,
          entries,
          known: None,
        })
      }
      Ty::Tuple(items) => Ty::Tuple(
        items
          .iter()
          .map(|item| self.declared_value_at(item, depth + 1, levels))
          .collect(),
      )
      .declared(),
      other => self.scope.heap.attach_declared(other),
    }
  }

  /// The type annotation `annotation` declares, read in module `module`. `Unknown` for what
  /// is not read, or names something that is not known there (yet).
  pub(super) fn resolve(&self, module: usize, annotation: &Annotation) -> Ty {
    self.resolve_at(Some(module), annotation)
  }

  /// Reports reading `attr` from `object` at `span` when `object` is an object of a class of
  /// the standard library, a builtin value, or a class of the standard library, that its stub
  /// says has no such attribute. Not on a path only Python 2 takes, nor for a name the
  /// project tests for or sets on some object. An error where no version of CPython has it, and a
  /// warning where only the stub says so. Returns what the read gives, if it is reported.
  pub(super) fn report_stub_lacks(&mut self, object: &Ty, attr: &str, span: TextRange) -> Option<Ty> {
    let py2_only = self
      .module
      .names
      .py2_only
      .iter()
      .any(|range| range.contains_range(span));
    // Typeshed leaves out most names that begin with an underscore, which are no part of what a
    // class offers: that a stub lacks one says nothing.
    if py2_only
      || attr.starts_with('_')
      || self.probed.contains(attr)
      || self.assigned_not_on_self.contains(attr)
    {
      return None;
    }
    let owner = self.stub_lacks(object, attr)?;
    let message = format!("`{owner}` has no attribute `{attr}`");
    if self.never_has(object, attr) {
      // On some paths only: which are taken is often decided by a test of what the value is
      // (`is_numpy(a)`), as of a key.
      self.missing_for_now = true;
      self.error(Rule::MissingAttribute, message, span);
      self.missing_for_now = false;
      return Some(Ty::Error);
    }
    // The standard library returned it, by its stub.
    if self.is_taken_on_trust(object) && self.only_stubs_declare(object) && self.nothing_has(attr) {
      self.report_nowhere(message, span);
      return Some(Ty::Error);
    }
    self.report(Diagnostic::new(Rule::MaybeMissingAttribute, message, span).with_types_note(STUB_CLASS_NOTE));
    Some(Ty::External)
  }

  /// Whether what is known of `object`, or of one it may be, is only what a stub or an annotation
  /// declares.
  fn is_taken_on_trust(&self, object: &Ty) -> bool {
    match object {
      Ty::Union(members) => members.iter().any(|member| self.is_taken_on_trust(member)),
      one => one.undeclared().1 || self.scope.heap.is_declared(one),
    }
  }

  /// Whether `object`, declared to be of its class, can only have been by a stub of the standard
  /// library, and not by an annotation of the project's, or by what a stub says of an object one was
  /// put on: an annotation may be wrong, of an object from anywhere at all. So it is where the project
  /// has none, or none but of plain builtin types, which lead to no object of another class.
  fn only_stubs_declare(&self, object: &Ty) -> bool {
    let names = |fact: fn(&hir::NameFacts) -> bool| self.modules.iter().any(|module| fact(&module.names));
    if !names(|names| names.annotates) {
      return true;
    }
    let beyond_builtins = |one: &Ty| match one.undeclared().0 {
      Ty::None => true,
      one => matches!(self.load(one), Ty::StubInstance(stub, _) if !stub.name.starts_with("builtins.")),
    };
    !names(|names| names.annotates_objects)
      && match object.undeclared().0 {
        Ty::Union(members) => members.iter().all(beyond_builtins),
        one => beyond_builtins(one),
      }
  }

  /// Whether nothing there is to be seen has anything under `attr`: no version of CPython, no stub
  /// of the standard library, and no file of the project, where every mention of the name is a read
  /// of it (`obj.attr`). An object declared to be of a class that lacks it fails the read even where
  /// it is of another.
  fn nothing_has(&self, attr: &str) -> bool {
    // What the interpreters were found to have leaves such names out.
    if attr.starts_with('_') {
      return false;
    }
    if let Some(known) = self.known_nowhere.borrow().get(attr) {
      return *known;
    }
    let mentioned = |source: &String| crate::stubs::has_word(source, attr, |before| !before.trim_end().ends_with('.'));
    let nowhere = !self.assigned_attributes.contains(attr)
      && !self.sources.iter().any(mentioned)
      && !crate::stubs::mentions(attr);
    self.known_nowhere.borrow_mut().insert(attr.to_string(), nowhere);
    nowhere
  }

  /// Reports a read of an attribute that nothing has (see [`TyCheck::nothing_has`]).
  fn report_nowhere(&mut self, message: String, span: TextRange) {
    self.whatever_it_is = true;
    self.missing_for_now = true;
    self.report(Diagnostic::new(Rule::MissingAttribute, message, span).with_note("nothing else has one of that name either"));
    self.missing_for_now = false;
    self.whatever_it_is = false;
  }

  /// Whether a read of an attribute that is not there is of no account here: something catches what it
  /// raises, or the code is only gone through for something else. So it is for a call: what the
  /// object is there is the caller's doing, and the read may be on a path taken only for others
  /// (`if node.kind == DOCUMENT: node.ids`), where what tells them apart is no longer known.
  fn passes_over_missing(&self) -> bool {
    self.quiet > 0
      || self.call_depth > 0
      || self.speculating > 0
      || self.catching.iter().any(|frame| frame.catches.catches(Rule::MissingAttribute))
  }

  /// Keeps a read of `attr` at `span` from an object of `class` (see `Analysis::read_of_tested`).
  fn note_read_of(&mut self, class: usize, attr: &str, span: TextRange) {
    if !self.passes_over_missing() && !self.class_reassigned {
      let read = (self.current, attr.to_string(), span);
      self.read_of_tested.entry(class).or_default().insert(read);
    }
  }

  /// Reports reading `attr` at `span` from `object`, of which nothing is known but its class: one
  /// whose contents were given up on, or a name that holds what `isinstance` found to be of a class on
  /// this path. A class of the standard library that lacks it is reported here, if everything does;
  /// what is read of one of the project's is kept for `type::unset-attribute`, which knows what its
  /// objects are given once everything has run.
  fn report_tested_lacks(&mut self, object: ExprId, object_ty: &Ty, attr: &str, span: TextRange) -> Option<Ty> {
    if let Expr::Name(name) = &self.module.exprs[object]
      && self.scope.is_guarded(name, attr)
    {
      return None;
    }
    // One of a class of the project's all the same, though what it holds was given up on. Not one
    // only declared to be: an annotation may be wrong.
    if let Some(class) = object_ty.instance_class()
      && !is_dunder(attr)
      && !self.is_own_object(object)
      && !self.is_taken_on_trust(object_ty)
      && self.only_forgotten(object_ty, attr)
    {
      self.note_read_of(class, attr, span);
      return None;
    }
    let Expr::Name(name) = &self.module.exprs[object] else {
      return None;
    };
    if *object_ty.undeclared().0 != Ty::External || is_dunder(attr) || self.class_reassigned {
      return None;
    }
    let tested = self.scope.stub_test(name).cloned();
    if let Some(TestedClass::Library(stub)) = &tested {
      let tested = Ty::StubInstance(stub.clone(), Vec::new()).declared();
      if !self.probed.contains(attr)
        && let Some(owner) = self.stub_lacks(&tested, attr)
        && self.nothing_has(attr)
      {
        self.report_nowhere(format!("`{owner}` has no attribute `{attr}`"), span);
        return Some(Ty::Error);
      }
      return None;
    }
    if self.passes_over_missing() {
      return None;
    }
    let read = (self.current, attr.to_string(), span);
    let found = self.scope.class_tests(name).iter().filter(|(_, truth)| *truth);
    let found: Vec<usize> = found.map(|(class, _)| *class).collect();
    match (found.as_slice(), tested) {
      ([class], None) => {
        self.read_of_tested.entry(*class).or_default().insert(read);
      }
      ([], Some(TestedClass::Later(class))) => {
        self.read_of_named.entry((self.current, class)).or_default().insert(read);
      }
      _ => {}
    }
    None
  }

  /// Whether `object`, which its stub says lacks `attr` (see [`TyCheck::stub_lacks`]), does under
  /// every version of CPython. Not one only declared to be of its class, by a stub or an
  /// annotation: that is no word on what it is.
  pub(super) fn never_has(&self, object: &Ty, attr: &str) -> bool {
    if object.undeclared().1 || self.scope.heap.is_declared(object) {
      return false;
    }
    let held = self.load(object);
    let class = match &held {
      Ty::Union(members) => return members.iter().all(|member| self.never_has(member, attr)),
      Ty::Dict { .. } if let Some(class) = self.dict_class(object) => match class {
        Some(Ty::Stub(stub)) => stub.name.to_string(),
        _ => return false,
      },
      Ty::StubInstance(stub, _) => stub.name.to_string(),
      Ty::Stub(stub) => {
        return !self.given_unseen_stubs.contains(&*stub.name)
          && self.stdlib.class_never_has(&stub.name, attr)
          && self.stdlib.class_never_has("builtins.type", attr);
      }
      Ty::Str(_) | Ty::StrAround(_) => "builtins.str".to_string(),
      Ty::Int(_) => "builtins.int".to_string(),
      Ty::Float(_) => "builtins.float".to_string(),
      Ty::Bool(_) => "builtins.bool".to_string(),
      Ty::List(_, _) => "builtins.list".to_string(),
      Ty::Set(_) => "builtins.set".to_string(),
      Ty::Dict { .. } => "builtins.dict".to_string(),
      Ty::Tuple(_) | Ty::TupleOf(_) => "builtins.tuple".to_string(),
      _ => return false,
    };
    !self.given_unseen_stubs.contains(&class) && self.stdlib.class_never_has(&class, attr)
  }

  /// Whether `object` is the first parameter of a method whose body is being gone through, or that
  /// of one around it (`self`). What it lacks is for `type::unset-attribute` to say, which knows
  /// of classes written to be completed by others.
  fn is_own_object(&self, object: ExprId) -> bool {
    let Expr::Name(name) = &self.module.exprs[object] else {
      return false;
    };
    self.fn_stack.iter().filter_map(|ctx| ctx.func).any(|id| {
      self.functions[id].class.is_some() && self.def(id).params.first().is_some_and(|first| first.name == *name)
    })
  }

  /// Reports reading `attr` from `object` at `span`, when `object` is declared to be of a class of
  /// the project and nothing in the project gives an object of it, or of a class that inherits
  /// from it, such an attribute.
  fn report_declared_lacks(&mut self, object: &Ty, attr: &str, span: TextRange) -> bool {
    if !self.scope.heap.is_declared(object)
      || is_dunder(attr)
      || self.probed.contains(attr)
      || self.assigned_not_on_self.contains(attr)
    {
      return false;
    }
    let Ty::Instance { class, name, attrs, .. } = self.load(object) else {
      return false;
    };
    if attrs.contains_key(attr)
      || !self.reads_plainly(class)
      || self.classes[class].set_by_name
      || self.classes.iter().enumerate().any(|(id, info)| {
        info.mro.contains(&class)
          && (self.is_opaque(id)
            || self.class_attribute(id, attr).is_some()
            || self.set_in_a_method(id, attr)
            || self.sets_by_name_in_a_method(id)
            || info.mro.iter().any(|base| self.classes[*base].declared.contains_key(attr)))
      })
    {
      return false;
    }
    self.report(
      Diagnostic::new(
        Rule::MaybeMissingAttribute,
        format!("`{name}` has no attribute `{attr}`"),
        span,
      )
      .with_types_note(self.declared_note()),
    );
    true
  }

  /// The type, as shown, of `object` when it is an object of a class of the standard library
  /// (a builtin value included) or such a class, and its stub says it has no attribute `attr`.
  /// Whether `object`, the base of every class, lacks `attr`, as its stub says.
  pub(super) fn object_lacks(&self, attr: &str) -> bool {
    let Some(crate::stubs::StubItem::Class { source, class, .. }) = self.stdlib.class_named("builtins", "object") else {
      return false;
    };
    matches!(
      self.stdlib.instance_member(&source, class, attr),
      crate::stubs::InstanceMember::Missing
    )
  }

  pub(super) fn stub_lacks(&self, object: &Ty, attr: &str) -> Option<String> {
    let (object, declared) = object.undeclared();
    let held = self.load(object);
    let builtin = |name: &str| -> Option<String> {
      // What the type has on Python 2, which typeshed's stubs do not describe.
      if PY2_METHODS
        .iter()
        .any(|(owner, method)| *owner == name && *method == attr)
      {
        return None;
      }
      let crate::stubs::StubItem::Class { source, class, .. } =
        self.stdlib.class_named("builtins", name)?
      else {
        return None;
      };
      matches!(
        self.stdlib.instance_member(&source, class, attr),
        crate::stubs::InstanceMember::Missing
      )
      .then(|| name.to_string())
    };
    match &held {
      // A dict of a class built on `dict`: what that class's stub has.
      Ty::Dict { .. } if let Some(class) = self.dict_class(object) => {
        let Ty::Stub(stub) = class? else {
          return None;
        };
        let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
          return None;
        };
        matches!(
          self.stdlib.instance_member(source, class, attr),
          crate::stubs::InstanceMember::Missing
        )
        .then(|| stub.name.to_string())
      }
      // Declared by a stub to be of a class its module has subclasses of, it may be of one.
      Ty::StubInstance(stub, _) if declared && self.stdlib.subclassed(stub.id) => None,
      Ty::StubInstance(stub, _) => {
        let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
          return None;
        };
        matches!(
          self.stdlib.instance_member(source, class, attr),
          crate::stubs::InstanceMember::Missing
        )
        .then(|| stub.name.to_string())
      }
      // A class: what its objects have, and what every class has from `type`.
      Ty::Stub(stub) => {
        let crate::stubs::StubItem::Class {
          source, class, ..
        } = &*self.stdlib.get(stub.id)
        else {
          return None;
        };
        let missing = self.stdlib.makes_instances_of(stub.id)
          && matches!(
            self.stdlib.instance_member(source, class, attr),
            crate::stubs::InstanceMember::Missing
          )
          && builtin("type").is_some();
        missing.then(|| format!("type[{}]", stub.name))
      }
      Ty::Str(_) | Ty::StrAround(_) => builtin("str"),
      Ty::Int(_) => builtin("int"),
      Ty::Float(_) => builtin("float"),
      // A comparison is taken to give a `bool`, though `__eq__` and the like may give
      // anything (`Model.name == "x"` builds a query): only `True` and `False` are certain.
      Ty::Bool(Some(_)) => builtin("bool"),
      Ty::List(_, _) => builtin("list"),
      Ty::Set(_) => builtin("set"),
      Ty::Dict { .. } => builtin("dict"),
      Ty::Tuple(_) | Ty::TupleOf(_) => builtin("tuple"),
      // Lacking it whichever the object is (`"r" | "w"`, `int | str`). Not when it may be
      // something an annotation says: a test that would have ruled that out (`isinstance`)
      // keeps it, as annotations are not enforced.
      Ty::Union(members) => {
        let mut owners: Vec<String> = Vec::new();
        for member in members {
          if member.undeclared().1 {
            return None;
          }
          let owner = self.stub_lacks(member, attr)?;
          if !owners.contains(&owner) {
            owners.push(owner);
          }
        }
        Some(owners.join(" | "))
      }
      _ => None,
    }
  }

  /// What reading `attr` from an object of the stub class `stub` gives.
  fn stub_instance_attribute(&self, stub: &crate::ty::StubRef, arguments: &[Ty], attr: &str) -> Ty {
    let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
      return Ty::External;
    };
    let (member, owner) = self.stdlib.instance_member_at(source, class, attr);
    let receiver = Ty::StubInstance(stub.clone(), arguments.to_vec());
    let bindings = || {
      let lineage = self.stdlib.lineage(source, class);
      self.stub_bindings(&lineage, owner, arguments, 0)
    };
    match member {
      crate::stubs::InstanceMember::Method(crate::stubs::StubItem::Function {
        name,
        source,
        signatures,
        skips_first,
        ..
      }) => self.stdlib.value(crate::stubs::StubItem::Function {
        name,
        source,
        signatures,
        skips_first,
        bindings: bindings(),
        receiver: Some(receiver),
      }),
      crate::stubs::InstanceMember::Declared { source, annotation } => self
        .stub_type(&source, annotation, Some(&receiver), &bindings())
        .declared_deep(),
      _ => Ty::External,
    }
  }

  /// What the type variables of class `index` of `lineage` stand for, for an object of its
  /// first class whose own stand for `arguments`: what each base on the way gives them.
  fn stub_bindings(
    &self,
    lineage: &crate::stubs::Lineage,
    index: usize,
    arguments: &[Ty],
    depth: u32,
  ) -> Vec<(String, Ty)> {
    let Some(class) = lineage.classes.get(index) else {
      return Vec::new();
    };
    let given: Vec<Ty> = match &class.via {
      Some((below, written)) if depth < 16 => {
        let source = &lineage.classes[*below].source;
        let known = self.stub_bindings(lineage, *below, arguments, depth + 1);
        written
          .iter()
          .map(|argument| {
            let expanded = self.stdlib.expand(source, argument);
            self.stub_type_of(source, &expanded, None, &known)
          })
          .collect()
      }
      Some(_) => Vec::new(),
      None if index == 0 => arguments.to_vec(),
      None => Vec::new(),
    };
    class
      .params
      .iter()
      .zip(given.into_iter().chain(std::iter::repeat(Ty::External)))
      .filter(|(param, _)| !param.is_empty())
      .map(|(param, ty)| (param.clone(), ty))
      .collect()
  }

  /// What iterating over `object`, an object of a stub class, gives, as its stub's
  /// `__iter__` and the iterator's `__next__` declare: `Unknown` when they do not say.
  pub(super) fn stub_elements(
    &self,
    stub: &crate::ty::StubRef,
    arguments: &[Ty],
    depth: u32,
  ) -> Ty {
    let iterator = self.stub_method_returns(stub, arguments, "__iter__");
    match iterator.undeclared().0 {
      Ty::Iterable(element) | Ty::Iterator(element) => (**element).clone(),
      Ty::StubInstance(next, next_arguments) if depth < 2 => {
        match self
          .stub_method_returns(next, next_arguments, "__next__")
          .undeclared()
          .0
        {
          // Its own iterator: what it gives is what `__next__` says.
          Ty::External => self.stub_elements(next, next_arguments, depth + 1),
          element => element.clone(),
        }
      }
      _ => Ty::External,
    }
  }

  /// What calling method `method` of an object of a stub class with nothing more returns,
  /// when it has one signature that declares it.
  pub(super) fn stub_method_returns(
    &self,
    stub: &crate::ty::StubRef,
    arguments: &[Ty],
    method: &str,
  ) -> Ty {
    let Ty::Stub(bound) = self.stub_instance_attribute(stub, arguments, method) else {
      return Ty::External;
    };
    let crate::stubs::StubItem::Function {
      signatures,
      source,
      receiver,
      bindings,
      ..
    } = &*self.stdlib.get(bound.id)
    else {
      return Ty::External;
    };
    match signatures.as_slice() {
      [only] => only.returns.as_ref().map_or(Ty::External, |annotation| {
        self.stub_type(source, annotation, receiver.as_ref(), bindings)
      }),
      _ => Ty::External,
    }
  }

  /// The type annotation `annotation` in stub module `source` declares, as a value: a class
  /// of the standard library gives an object of it, read through what its stub says. `Self`
  /// is `receiver`, and a type variable what `bindings` says it stands for.
  pub(super) fn stub_type(
    &self,
    source: &str,
    annotation: &'static Annotation,
    receiver: Option<&Ty>,
    bindings: &[(String, Ty)],
  ) -> Ty {
    let expanded = self.stdlib.parameter(source, annotation);
    self.stub_type_of(source, &expanded.0, receiver, bindings)
  }

  fn stub_type_of(
    &self,
    source: &str,
    annotation: &Annotation,
    receiver: Option<&Ty>,
    bindings: &[(String, Ty)],
  ) -> Ty {
    let each = |argument: &Annotation| self.stub_type_of(source, argument, receiver, bindings);
    match annotation {
      Annotation::Union(members) => Ty::union(members.iter().map(each)),
      Annotation::Name(name) | Annotation::Generic(name, _) if name == "Self" => {
        receiver.cloned().unwrap_or(Ty::External)
      }
      Annotation::Name(name) => {
        if let Some((_, bound)) = bindings.iter().find(|(param, _)| param == name) {
          return bound.clone();
        }
        let read = self.resolve_at(None, annotation);
        if read != Ty::External {
          return read;
        }
        self.stub_class_object(source, name, Vec::new())
      }
      Annotation::Qualified(name) => {
        let read = self.resolve_at(None, annotation);
        if read != Ty::External {
          return read;
        }
        self.stub_class_object(source, name, Vec::new())
      }
      Annotation::Generic(name, arguments) => {
        if let Some(read) = self.resolve_generic(name, arguments, &each) {
          return read;
        }
        self.stub_class_object(source, name, arguments.iter().map(each).collect())
      }
      other => self.resolve_at(None, other),
    }
  }

  /// An object of the stub class `name` means in stub module `source`, its type variables
  /// standing for `arguments`.
  fn stub_class_object(&self, source: &str, name: &str, arguments: Vec<Ty>) -> Ty {
    // `object`, `type` and `Any` say nothing of what the value has.
    if matches!(hir::last(name), "object" | "type" | "Any") {
      return Ty::External;
    }
    match self.stdlib.class_named(source, name) {
      Some(item) => match self.stdlib.value(item) {
        Ty::Stub(stub) => Ty::StubInstance(stub, arguments),
        _ => Ty::External,
      },
      None => Ty::External,
    }
  }

  /// [`TyCheck::resolve`], for an annotation written in `module`, or in a stub with `None`:
  /// there, a name that is not a builtin type or one from `typing` says nothing.
  pub(super) fn resolve_at(&self, module: Option<usize>, annotation: &Annotation) -> Ty {
    let class = |name: &str| self.class_named_in(module?, name);
    match annotation {
      Annotation::None => Ty::None,
      Annotation::Union(members) => {
        // Kept apart: joined as values on two paths would be, a list of strings or of numbers is
        // a list of either.
        let mut each: Vec<Ty> = Vec::new();
        for member in members {
          let ty = self.resolve_at(module, member);
          let members = match ty {
            Ty::Union(members) => members.into_vec(),
            ty => vec![ty],
          };
          for ty in members {
            if !each.contains(&ty) {
              each.push(ty);
            }
          }
        }
        match each.len() {
          _ if each.contains(&Ty::External) => Ty::External,
          1 => each.remove(0),
          _ => Ty::Union(each.into()),
        }
      }
      Annotation::Literal(values) => {
        let mut members: Vec<Ty> = values
          .iter()
          .map(|value| match value {
            LiteralValue::Int(value) => Ty::Int(Some(*value)),
            LiteralValue::Str(value) => Ty::Str(Some(value.clone().into())),
            LiteralValue::Bool(value) => Ty::Bool(Some(*value)),
            LiteralValue::None => Ty::None,
          })
          .collect();
        // Kept apart: joined as values on two paths would be, `"r"` and `"w"` are any `str`.
        match members.len() {
          1 => members.remove(0),
          _ => Ty::Union(members.into()),
        }
      }
      Annotation::List(_) | Annotation::Ellipsis | Annotation::Unknown => Ty::External,
      Annotation::Name(name) => match module.and_then(|module| self.resolve_alias(module, name)) {
        Some(aliased) => aliased,
        None => class(name).unwrap_or_else(|| self.resolve_builtin(name)),
      },
      Annotation::Qualified(name) => match module {
        // `module.Alias`, a type alias of a module of the project.
        Some(module)
          if let Some((holder, short)) = name.rsplit_once('.')
            && let Some(Ty::Module(holder)) = self.named_holder(module, holder)
            && let Some(holder) = self.index.module(&holder)
            && let Some(aliased) = self.resolve_alias(holder, short) =>
        {
          aliased
        }
        Some(module) => self.resolve_qualified(module, name),
        None => self.resolve_builtin(hir::last(name)),
      },
      Annotation::Generic(name, arguments) => {
        let mut name = name.as_str();
        let found = match (module, name.rsplit_once('.')) {
          (Some(module), Some((holder, short))) => match self.named_holder(module, holder) {
            Some(Ty::Module(holder)) if hir::TYPING_MODULES.contains(&&*holder) => {
              name = short;
              None
            }
            _ => Some(self.resolve_qualified(module, name)),
          },
          _ => class(name),
        };
        if let Some(found) = found {
          return match found {
            Ty::StubInstance(stub, _) => Ty::StubInstance(
              stub,
              arguments
                .iter()
                .map(|argument| self.resolve_at(module, argument))
                .collect(),
            ),
            found => found,
          };
        }
        self
          .resolve_generic(name, arguments, &|argument| {
            self.resolve_at(module, argument)
          })
          .unwrap_or(Ty::External)
      }
    }
  }

  /// What `name` says as an annotation in `module` where it is a type alias (see
  /// [`TyCheck::type_alias`]): what the alias says, read where it is defined. `None` where it is
  /// not one.
  fn resolve_alias(&self, module: usize, name: &str) -> Option<Ty> {
    // An alias may name itself, or one that names it.
    const MAX_ALIASES: u32 = 8;
    let (at, annotation) = self.type_alias(module, name)?;
    if self.alias_depth.get() >= MAX_ALIASES {
      return Some(Ty::External);
    }
    self.alias_depth.set(self.alias_depth.get() + 1);
    let aliased = self.resolve_at(Some(at), annotation);
    self.alias_depth.set(self.alias_depth.get() - 1);
    Some(aliased)
  }

  /// What `name`, a module-level name of `module`, says as an annotation: an object of the class it
  /// holds, or `Unknown` for anything else it holds. `None` where nothing known is under the name,
  /// which is then read by itself (`List`).
  fn class_named_in(&self, module: usize, name: &str) -> Option<Ty> {
    // The annotation is evaluated where it is written, with what the name means there and
    // then. That is the class the module has under the name now only if nothing else is
    // ever bound to the name, in the module or in a class or function in it.
    let bound_once = || {
      let module = &self.modules[module];
      !module.rebound_names.iter().any(|n| n == name)
        && !module.nested_bound_names.iter().any(|n| n == name)
    };
    // A class of `typing` (or `collections.abc`) that is not one of its IO classes is read by its
    // name (`Sequence[int]`), as `typing` describes it: by what a value has.
    let typing_form = |class: &Ty| {
      matches!(class, Ty::Stub(stub) if ["typing.", "typing_extensions.", "collections.abc."]
        .iter()
        .any(|prefix| stub.name.strip_prefix(prefix).is_some_and(|name| !IO_CLASSES.contains(&name))))
    };
    // What a type checker is told the name is comes first, whatever the program has under it.
    match self.type_only(module, name) {
      Some(class) if typing_form(&class) => return None,
      Some(class @ (Ty::Class { .. } | Ty::Stub(_))) => return Some(self.object_declared_of(&class)),
      Some(Ty::External) | None => {}
      Some(_) => return Some(Ty::External),
    }
    match self.scope.module_variable(module, name)? {
      class if typing_form(class) && bound_once() => None,
      class @ (Ty::Class { .. } | Ty::Stub(_)) if bound_once() => Some(self.object_declared_of(class)),
      // Imported from somewhere that is not followed, as `List` is from `typing`: read by
      // its name.
      Ty::External => None,
      // The name means something else in this module than it does in `typing`.
      _ => Some(Ty::External),
    }
  }

  /// An object of `class`, as an annotation that names it declares.
  pub(super) fn object_declared_of(&self, class: &Ty) -> Ty {
    match class {
      Ty::Class { id, name } => Ty::Instance {
        class: *id,
        name: name.clone(),
        attrs: IndexMap::default().into(),
        partial: true,
      },
      // What a class of `typing` describes is told by what a value has, not by its class.
      Ty::Stub(stub) if stub.name.strip_prefix("typing.").is_some_and(|name| !IO_CLASSES.contains(&name)) => Ty::External,
      Ty::Stub(stub) if self.stdlib.makes_instances_of(stub.id) => match stub.name.strip_prefix("builtins.") {
        Some("object" | "type") => Ty::External,
        // One held as a value of its own kind.
        Some(name) => match self.resolve_builtin(name) {
          Ty::External => Ty::StubInstance(stub.clone(), Vec::new()),
          known => known,
        },
        None => Ty::StubInstance(stub.clone(), Vec::new()),
      },
      _ => Ty::External,
    }
  }

  /// Where `expr` is `C[item]`, and `C` a class that leaves it to `typing`, or to the builtin, what
  /// that gives: an alias, which stands for `C` where it is listed as a base, by its
  /// `__mro_entries__` (3.3.3.2), and where it is called. `C`, with where it is written, both it
  /// and the item evaluated; `None`, with nothing evaluated, for anything else.
  fn subscripted_class(&mut self, expr: ExprId) -> Option<(ExprId, Ty)> {
    let Expr::Subscript { object, index } = &self.module.exprs[expr] else {
      return None;
    };
    let (object, index) = (*object, *index);
    let gives_alias = match self.peek_value(object).or_else(|| self.peek_class(object))? {
      Ty::Class { id, .. } => self.subscripts_as_generic(id),
      // All of those that can be subscripted give one. So does each generic class `typing` has a
      // name for (`Mapping`), whose stub does not say that it can be.
      Ty::Stub(stub) => {
        stub.name.starts_with("typing.") || self.stdlib.class_defines(stub.id, "__class_getitem__").is_some()
      }
      _ => false,
    };
    if !gives_alias {
      return None;
    }
    let class = self.infer_expr(object);
    self.infer_expr(index);
    Some((object, class))
  }

  /// Whether `Generic` is among the bases class `class` lists.
  fn lists_generic(&self, class: usize) -> bool {
    let listed = self.classes[class].library_bases.iter().flatten();
    listed
      .copied()
      .any(|id| self.library_base(self.stdlib.get(id).name()) == Some(library::Base::Generic))
  }

  /// Whether subscripting class `class` gives an alias of it, if anything: no class of the
  /// project it is or inherits from says what it gives, nor its metaclass, nor may one not known.
  fn subscripts_as_generic(&self, class: usize) -> bool {
    let info = &self.classes[class];
    let known = |base: &usize| {
      let base = &self.classes[*base];
      base.library_bases.is_some() && !base.replaced && !base.set_by_name
    };
    let lacks_getitem = |id: u32| self.stdlib.class_defines(id, "__getitem__") == Some(false);
    info.mro.iter().all(known)
      && self.class_attribute_through(class, "__class_getitem__", true).is_none()
      && match &info.made_by {
        Some(Ty::Class { id, .. }) => {
          self.class_attribute(*id, "__getitem__").is_none()
            && self.classes[*id].mro.iter().all(|base| {
              let listed = self.classes[*base].library_bases.iter().flatten();
              known(base) && listed.copied().all(lacks_getitem)
            })
        }
        Some(Ty::Stub(stub)) => lacks_getitem(stub.id),
        _ => false,
      }
  }

  /// What `holder`, a module written out (`nodes`, `collections.abc`), is in `module`.
  fn named_holder(&self, module: usize, holder: &str) -> Option<Ty> {
    let mut parts = holder.split('.');
    let first = parts.next()?;
    let mut held = self
      .type_only(module, first)
      .or_else(|| self.scope.module_variable(module, first).cloned())?;
    for part in parts {
      held = self.lookup_attribute(&held, part)?;
    }
    Some(held)
  }

  /// What `name`, written with the modules it is reached through (`nodes.List`,
  /// `asyncio.StreamWriter`), says as an annotation in `module`.
  fn resolve_qualified(&self, module: usize, name: &str) -> Ty {
    let Some((holder, class)) = name.rsplit_once('.') else {
      return self.resolve_builtin(name);
    };
    match self.named_holder(module, holder) {
      Some(Ty::Module(holder)) => match self.index.module(&holder) {
        Some(holder) => self
          .class_named_in(holder, class)
          .unwrap_or(Ty::External),
        None if &*holder == "builtins" || hir::TYPING_MODULES.contains(&&*holder) => {
          self.resolve_builtin(class)
        }
        None => match self.lookup_attribute(&Ty::Module(holder), class) {
          Some(class) => self.object_declared_of(&class),
          None => Ty::External,
        },
      },
      _ => Ty::External,
    }
  }

  /// What generic `name` with `arguments` means as an annotation, when it is one of the
  /// builtin or `typing` ones read here, each argument read by `each`.
  fn resolve_generic(
    &self,
    name: &str,
    arguments: &[Annotation],
    each: &dyn Fn(&Annotation) -> Ty,
  ) -> Option<Ty> {
    let boxed = |ty: Ty| Box::new(ty);
    let argument = |index: usize| arguments.get(index).map_or(Ty::External, each);
    Some(match name {
      "list" | "List" => Ty::List(boxed(argument(0)), None),
      "set" | "Set" | "frozenset" | "FrozenSet" => Ty::Set(boxed(argument(0))),
      "dict" | "Dict" => Ty::dict(argument(0), argument(1)),
      // `tuple[int, ...]` is of any length, which a tuple type here is not.
      // So is `tuple[*Ts]`, also written `tuple[Unpack[Ts]]` (PEP 646).
      "tuple" | "Tuple"
        if arguments.iter().any(|argument| match argument {
          Annotation::Ellipsis | Annotation::Unknown => true,
          Annotation::Generic(name, _) => hir::last(name) == "Unpack",
          _ => false,
        }) =>
      {
        Ty::External
      }
      "tuple" | "Tuple" => Ty::Tuple(arguments.iter().map(each).collect()),
      "Optional" => Ty::union([argument(0), Ty::None]),
      "Union" => Ty::union((0..arguments.len()).map(argument)),
      "Callable" => Ty::Callable {
        params: match arguments.first() {
          Some(Annotation::List(params)) => Some(params.iter().map(each).collect()),
          _ => None,
        },
        keywords: Vec::new(),
        ret: boxed(argument(1)),
      },
      "Iterable" | "Sequence" | "Collection" => Ty::Iterable(boxed(argument(0))),
      "Iterator" | "Generator" => Ty::Iterator(boxed(argument(0))),
      "IO" => self.stub_class_object("typing", name, vec![argument(0)]),
      // The aliases `typing` keeps of the classes of `collections` (PEP 585).
      "Deque" => self.stub_class_object("collections", "deque", vec![argument(0)]),
      "DefaultDict" => self.stub_class_object("collections", "defaultdict", vec![argument(0), argument(1)]),
      "OrderedDict" => self.stub_class_object("collections", "OrderedDict", vec![argument(0), argument(1)]),
      "Counter" => self.stub_class_object("collections", "Counter", vec![argument(0)]),
      "ChainMap" => self.stub_class_object("collections", "ChainMap", vec![argument(0), argument(1)]),
      // Qualifiers of what they are given: what is declared is that (PEP 591, PEP 526, PEP 593,
      // PEP 655, PEP 705).
      "Final" | "ClassVar" | "Annotated" | "Required" | "NotRequired" | "ReadOnly" => argument(0),
      _ => return None,
    })
  }

  /// What a name that is not a class of the module means as an annotation.
  fn resolve_builtin(&self, name: &str) -> Ty {
    let boxed = |ty: Ty| Box::new(ty);
    match name {
      "int" => Ty::Int(None),
      // As PEP 484 has it, an `int` will do where a `float` is declared.
      "float" => Ty::union([Ty::Float(None), Ty::Int(None)]),
      // `typing.LiteralString`: a `str` written out, or made of ones that were.
      "str" | "LiteralString" => Ty::Str(None),
      "bool" => Ty::Bool(None),
      "list" | "List" => Ty::List(boxed(Ty::External), None),
      "set" | "Set" | "frozenset" | "FrozenSet" => Ty::Set(boxed(Ty::External)),
      "dict" | "Dict" => Ty::dict(Ty::External, Ty::External),
      "Callable" => Ty::Callable {
        params: None,
        keywords: Vec::new(),
        ret: boxed(Ty::External),
      },
      "Iterable" | "Sequence" | "Collection" => Ty::Iterable(boxed(Ty::External)),
      "Iterator" | "Generator" => Ty::Iterator(boxed(Ty::External)),
      name if IO_CLASSES.contains(&name) => self.stub_class_object("typing", name, Vec::new()),
      // Any other builtin class (`bytes`, `complex`): an object of it, as its stub declares it.
      name => self.stub_class_object("builtins", name, Vec::new()),
    }
  }

  /// Whether no value of type `actual` is of the declared type `declared`: each thing it
  /// may be fails to be, and so does each thing a collection may hold. What a function
  /// returns is the join of its paths, some of which may never be taken together, so only
  /// this much is said against it.
  fn fits_nowhere(&self, actual: &Ty, declared: &Ty) -> bool {
    let (actual, _) = actual.undeclared();
    if let Ty::Union(members) = actual {
      return members
        .iter()
        .all(|member| self.fits_nowhere(member, declared));
    }
    match (self.scope.heap.load(actual), declared) {
      (Ty::List(element, _), Ty::List(wanted, _)) | (Ty::Set(element), Ty::Set(wanted)) => {
        *element != Ty::Never && self.fits_nowhere(&element, wanted)
      }
      (
        Ty::Dict { key, value, .. },
        Ty::Dict {
          key: wanted_key,
          value: wanted_value,
          ..
        },
      ) => {
        *key != Ty::Never
          && (self.fits_nowhere(&key, wanted_key) || self.fits_nowhere(&value, wanted_value))
      }
      _ => self.fits(actual, declared) == Some(false),
    }
  }

  /// Whether a value of type `actual` is of the declared type `declared`, when that is
  /// certain either way.
  pub(super) fn fits(&self, actual: &Ty, declared: &Ty) -> Option<bool> {
    let (actual, _) = actual.undeclared();
    // A lost value may be anything: whether it fits is not known.
    if actual.is_lost() {
      return None;
    }
    // A value that may be several things must be acceptable as each of them.
    if let Ty::Union(members) = actual {
      let fits: Vec<Option<bool>> = members
        .iter()
        .map(|member| self.fits(member, declared))
        .collect();
      return if fits.contains(&Some(false)) {
        Some(false)
      } else if fits.iter().all(|fit| *fit == Some(true)) {
        Some(true)
      } else {
        None
      };
    }
    // It has to be one of the things it may be declared as.
    if let Ty::Union(alternatives) = declared {
      let fits: Vec<Option<bool>> = alternatives
        .iter()
        .map(|alternative| self.fits(actual, alternative))
        .collect();
      return if fits.contains(&Some(true)) {
        Some(true)
      } else if fits.iter().all(|fit| *fit == Some(false)) {
        // A list of one of them on each of several paths is held as a list of any of them.
        let one_of_several = match self.scope.heap.load(actual) {
          Ty::List(element, _) => match *element {
            Ty::Union(members) => members.into_iter().map(|one| Ty::List(Box::new(one), None)).collect(),
            _ => Vec::new(),
          },
          _ => Vec::new(),
        };
        let fits_somewhere = |one: &Ty| alternatives.iter().any(|alternative| self.fits(one, alternative) != Some(false));
        match !one_of_several.is_empty() && one_of_several.iter().all(fits_somewhere) {
          true => None,
          false => Some(false),
        }
      } else {
        None
      };
    }
    let held = self.scope.heap.load(actual);
    // What kind of thing it certainly is; `None` when that is not known.
    let definite = match &held {
      Ty::Instance { class, .. } => !self.is_opaque(*class),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::List(_, _)
      | Ty::Set(_)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Function { .. }
      | Ty::BoundMethod { .. } => true,
      _ => false,
    };
    let otherwise = definite.then_some(false);
    match (declared, &held) {
      (Ty::External | Ty::Error, _) => None,
      // A class of the standard library may be one other classes are registered with, or that
      // others do as well as (`os.PathLike`): only `None` is certainly not of it.
      (Ty::StubInstance(wanted, _), Ty::StubInstance(stub, _))
        if wanted.id == stub.id || self.stdlib.inherits(stub.id, wanted.id) =>
      {
        Some(true)
      }
      (Ty::StubInstance(..), Ty::None) => Some(false),
      (Ty::StubInstance(..), _) => None,
      // A literal: the value itself has to match, when it is known.
      (Ty::Int(Some(wanted)), Ty::Int(Some(value))) => Some(wanted == value),
      (Ty::Str(Some(wanted)), Ty::Str(Some(value))) => Some(wanted == value),
      // Text known to start and end otherwise than the literal is not it.
      (Ty::Str(Some(wanted)), Ty::StrAround(around)) => {
        (!wanted.starts_with(&around.start) || !wanted.ends_with(&around.end)).then_some(false)
      }
      (Ty::Bool(Some(wanted)), Ty::Bool(Some(value))) => Some(wanted == value),
      (Ty::Int(Some(_)), Ty::Int(None) | Ty::Bool(_))
      | (Ty::Str(Some(_)), Ty::Str(None))
      | (Ty::Bool(Some(_)), Ty::Bool(None)) => None,
      (Ty::Int(None), Ty::Int(_) | Ty::Bool(_)) => Some(true),
      (Ty::Float(_), Ty::Float(_) | Ty::Int(_) | Ty::Bool(_)) => Some(true),
      (Ty::Str(None), Ty::Str(_) | Ty::StrAround(_)) => Some(true),
      (Ty::Bool(None), Ty::Bool(_)) => Some(true),
      (Ty::None, Ty::None) => Some(true),
      // A class with a base outside the project may be a protocol, which a value fits by what
      // it has, or accept as its own whatever it likes; and a value of such a class may
      // inherit from anything, `int` included.
      (Ty::Instance { class: wanted, .. }, _) if self.is_opaque(*wanted) => None,
      (Ty::Instance { class: wanted, .. }, Ty::Instance { class, .. }) => {
        self.is_subclass(*class, *wanted)
      }
      (Ty::List(wanted, _), Ty::List(element, _)) | (Ty::Set(wanted), Ty::Set(element)) => {
        match **element {
          Ty::Never => Some(true),
          _ => self.fits(element, wanted),
        }
      }
      (
        Ty::Dict { key, value, .. },
        Ty::Dict {
          key: held_key,
          value: held_value,
          ..
        },
      ) => match (&**held_key, &**held_value) {
        (Ty::Never, _) => Some(true),
        _ => match (self.fits(held_key, key), self.fits(held_value, value)) {
          (Some(false), _) | (_, Some(false)) => Some(false),
          (Some(true), Some(true)) => Some(true),
          _ => None,
        },
      },
      (Ty::Tuple(wanted), Ty::Tuple(items)) => {
        if wanted.len() != items.len() {
          return Some(false);
        }
        let fits: Vec<Option<bool>> = items
          .iter()
          .zip(wanted)
          .map(|(item, wanted)| self.fits(item, wanted))
          .collect();
        if fits.contains(&Some(false)) {
          Some(false)
        } else if fits.iter().all(|fit| *fit == Some(true)) {
          Some(true)
        } else {
          None
        }
      }
      (Ty::Callable { .. }, _) => match self.is_callable(actual) {
        Some(false) => Some(false),
        _ => None,
      },
      (Ty::Iterable(_) | Ty::Iterator(_), _) => match self.is_iterable(actual) {
        Some(false) => Some(false),
        _ => None,
      },
      _ => otherwise,
    }
  }

  /// The class this value is certainly an instance of. An object handed to code that is not
  /// followed may hold anything by now, but it is still of the class it was made as: what
  /// changes an object's class is assigning its `__class__`, and when the project does that
  /// anywhere, an object nothing is known about is not taken to be of any class.
  pub(super) fn class_of(&self, ty: &Ty) -> Option<usize> {
    match self.load(ty) {
      Ty::Instance { class, .. } => Some(class),
      Ty::External if !self.class_reassigned && !self.scope.heap.is_declared(ty) => match ty {
        Ty::Ref(ObjectRef {
          kind: ObjectKind::Instance(class),
          ..
        }) => Some(*class),
        _ => None,
      },
      _ => None,
    }
  }

  /// Whether what function `func` was inferred to require of its arguments still holds: no
  /// class its definition looked at has been changed since.
  pub(super) fn requirements_hold(&self, func: usize) -> bool {
    let info = &self.functions[func];
    info
      .relied_on
      .iter()
      .all(|(class, patches)| self.classes[*class].patches == *patches)
      && info
        .relied_on_functions
        .iter()
        .all(|function| !self.functions[*function].replaced)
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
      self.world_epoch += 1;
      self.function_epoch += 1;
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
        return false;
      }
      if let Ty::StubInstance(stub, _) = self.scope.heap.load(member.undeclared().0) {
        let lacks = |name| self.stdlib.class_defines(stub.id, name) == Some(false);
        return lacks("__bool__") && lacks("__len__");
      }
      self.class_of(member.undeclared().0).is_some_and(|class| {
        !self.bases_hidden(class)
          && !self.classes[class].outside
          && ["__bool__", "__len__"].iter().all(|name| self.class_attribute(class, name).is_none())
      })
    };
    let kept: Vec<Ty> = members.iter().filter(|member| !truthy(member)).cloned().collect();
    if kept.is_empty() || kept.len() == members.len() {
      return part;
    }
    self.relied_on_declared.set(true);
    Ty::union(kept)
  }

  /// Whether the value `ty` of `expr`, just inferred, is truthy, when that is known: from
  /// the value, or from how it was worked out (`flag and x is not None` with `x` being
  /// `None` is falsy, whatever `flag` is).
  pub(super) fn truth_of(&mut self, expr: ExprId, ty: &Ty) -> Option<bool> {
    let decided = match self.decided_truth.take() {
      Some((decided, truth)) if decided == expr => Some(truth),
      _ => None,
    };
    self.truthiness_of(ty).or(decided)
  }

  /// Where `attr`, found to be `found`, is set on some paths only by a class that `class`
  /// inherits from, and by another after it: whether reading it surely gives something.
  fn surely_inherited(&self, class: usize, attr: &str, found: &Ty) -> Option<bool> {
    if *found != Ty::External {
      return None;
    }
    let each = self.inherited_on_some_paths(class, attr)?;
    Some(!each.iter().any(|held| *held == Ty::Absent || is_property(held) || self.has_own_get(held)))
  }

  /// Whether `held`, or something it may be, is an object of a class that defines a `__get__`
  /// of the project's.
  fn has_own_get(&self, held: &Ty) -> bool {
    match held {
      Ty::Union(members) => members
        .iter()
        .any(|member| is_property(member) || self.has_own_get(member)),
      held => self
        .class_of(held)
        .is_some_and(|of| matches!(self.class_attribute(of, "__get__"), Some(Ty::Function { .. }))),
    }
  }

  /// Whether `object` has attribute `attr`, when that is certain either way.
  pub(super) fn has_attribute(&self, object: &Ty, attr: &str) -> Option<bool> {
    // Every object has its class, whatever else it has or answers for, unless its class
    // answers every read itself (`__getattribute__`).
    if attr == "__class__"
      && let Some(class) = object.instance_class()
      && !self.classes[class].reads_hooked
    {
      return Some(true);
    }
    if let Some(held) = self.perhaps_inheriting(object) {
      return self.is_method_of_declared(held, attr).then_some(true);
    }
    let held = self.load(object);
    match &held {
      Ty::Instance {
        class,
        attrs,
        partial,
        ..
      } => {
        let info = &self.classes[*class];
        if info.reads_hooked {
          None
        } else if attrs
          .get(attr)
          .is_some_and(|held| held.without_absent().is_none())
        {
          Some(true)
        } else if let Some(found) = self.class_attribute(*class, attr) {
          // Set on the class on some paths only, or one of what it was given under names not
          // known: there or not.
          if found.without_absent().is_some() {
            return None;
          }
          // A descriptor whose `__get__` is the project's, which may raise `AttributeError`
          // (data model 3.3.2.2): `hasattr` is what reading it does.
          if self.has_own_get(found) {
            return None;
          }
          if let Some(sure) = self.surely_inherited(*class, attr, found) {
            return sure.then_some(true);
          }
          // An unknown value on a class that has been changed may be one it was given on a
          // path, or by a file, that is not this one.
          (*found != Ty::External || !self.is_opaque(*class)).then_some(true)
        } else if self.is_opaque(*class)
          || *partial
          // Every object has `object`'s; any other its class and bases do not give it, it lacks.
          || is_dunder(attr) && !self.object_lacks(attr)
          || info.mro.iter().any(|base| self.classes[*base].set_by_name)
          // Set on some paths, not on others.
          || attrs.contains_key(attr)
        {
          None
        } else {
          Some(false)
        }
      }
      // `None` has the attributes every object has, and no others.
      Ty::None if !is_dunder(attr) => Some(false),
      // Each of several: known when it is the same for every one.
      Ty::Union(members) => {
        let mut each = members
          .iter()
          .map(|member| self.has_attribute(member, attr));
        let first = each.next()??;
        each.all(|known| known == Some(first)).then_some(first)
      }
      // A function of the project's has the attributes every function has, and what is
      // assigned on it: none, unless something in the project assigns one so, or it was
      // handed to code not followed, which may give it any. (Python 2's `func_name` and the
      // like are not said of.)
      Ty::Function { .. } | Ty::BoundMethod { .. } if !is_dunder(attr) => {
        let function: &Ty = match &held {
          Ty::BoundMethod { function, .. } => function,
          function => function,
        };
        let Ty::Function { id, .. } = function else {
          return None;
        };
        // What is set on it is in its `__dict__`: anything set on it went there, or left what it
        // has not known (`attrs_lost`).
        let known_dict = match self.function_dict_has(&held, attr) {
          Some(Some(true)) => return Some(true),
          Some(None) => return None,
          Some(Some(false)) => true,
          None => false,
        };
        let info = &self.functions[*id];
        (!attr.starts_with("func_")
          && !info.released
          && !info.attrs_lost
          && !info.altered
          && (known_dict || !self.assigned_not_on_self.contains(attr)))
        .then_some(false)
      }
      // A class: what it, its bases or its metaclass define.
      Ty::Class { id, .. } => {
        if self.classes[*id].reads_hooked {
          None
        } else if self.class_lacks(*id, attr) {
          Some(false)
        } else {
          match self.class_attribute(*id, attr) {
            // Set on some path and not on another.
            Some(found) if found.without_absent().is_some() => None,
            // Its `__get__` is asked for a class too, and may raise (3.3.2.3).
            Some(found) if self.has_own_get(found) => None,
            Some(found) if let Some(sure) = self.surely_inherited(*id, attr, found) => sure.then_some(true),
            Some(found) if *found != Ty::External || !self.is_opaque(*id) => Some(true),
            _ => None,
          }
        }
      }
      // A module of the project: what it has bound so far, or its `__getattr__` answers.
      Ty::Module(module) => self.module_has(module, attr),
      // A `property` object has no `__dict__`: what its type defines, and nothing else. A
      // `staticmethod` or `classmethod` object has one, as a function has (from Python 3.10):
      // what its type defines, and what is set on it, which is nothing unless the project
      // assigns the name on something other than `self`, or the function it holds went to code
      // not followed, which may have had the object too.
      Ty::Descriptor(kind, function) if !is_dunder(attr) => {
        let type_name = match kind {
          DescriptorKind::Property(..) => "property",
          DescriptorKind::Static => "staticmethod",
          DescriptorKind::Class => "classmethod",
          DescriptorKind::Cached => return None,
        };
        let crate::stubs::StubItem::Class { source, class, .. } =
          self.stdlib.class_named("builtins", type_name)?
        else {
          return None;
        };
        match self.stdlib.instance_member(&source, class, attr) {
          crate::stubs::InstanceMember::Missing => {}
          crate::stubs::InstanceMember::Unknown => return None,
          _ => return Some(true),
        }
        let nothing_set = match kind {
          DescriptorKind::Property(..) => true,
          _ => {
            !self.assigned_not_on_self.contains(attr)
              && matches!(&**function, Ty::Function { id, .. } if {
                let info = &self.functions[*id];
                !info.released && !info.attrs_lost && !info.altered
              })
          }
        };
        nothing_set.then_some(false)
      }
      // A builtin value, or an object of a class of the standard library, its stub says
      // lacks it (`hasattr("s", "contribute_to_class")`): it cannot be given one.
      Ty::Str(_) | Ty::StrAround(_)
      | Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(Some(_))
      | Ty::List(..)
      | Ty::Set(_)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
        if !is_dunder(attr) && self.stub_lacks(object, attr).is_some() =>
      {
        Some(false)
      }
      // A builtin class (`object`, `int`), which cannot be given attributes (data model 3.2):
      // what its stub and `type`'s say it has, and no more. Not what Python 2's has.
      Ty::Stub(stub)
        if !is_dunder(attr)
          && let Some(own) = stub.name.strip_prefix("builtins.")
          && !PY2_METHODS.iter().any(|(owner, method)| *owner == own && *method == attr)
          && self.stub_lacks(object, attr).is_some() =>
      {
        Some(false)
      }
      // What `len()` and a subscript ask the type for (3.3.7): a builtin value has it as its type
      // does (an iterator has neither).
      _ if matches!(attr, "__len__" | "__getitem__") => self.has_item_method(&held, attr),
      _ => None,
    }
  }

  /// What looking up `attr` on `receiver` gives for the class-level value `found`: a method
  /// bound to the receiver, or the value itself.
  /// What reading a class attribute holding `found` gives, through `receiver`. Inside a
  /// function definition a value the class holds now is not to be relied on: the body runs
  /// later.
  fn class_value(&self, receiver: &Ty, found: &Ty) -> Ty {
    match found {
      Ty::Function { .. } | Ty::Class { .. } => Self::bind_method(receiver, found),
      // One of several, each read as it would be: a function the class may hold is bound
      // all the same.
      Ty::Union(members) => Ty::union(members.iter().map(|member| self.class_value(receiver, member))),
      // An object of a class of the standard library that defines `__get__`: a descriptor,
      // whose `__get__` gives what reading it through an object gives (3.3.2.3), not the
      // object itself. What that is, is not followed here.
      held if self.stub_descriptor(held) => Ty::External,
      Ty::Descriptor(kind, function) => {
        let class = self.class_of(receiver).map(|id| Ty::Class {
          id,
          name: self.class_name(id).into(),
        });
        Self::through_descriptor(*kind, function, class)
      }
      value if self.scope.is_forgetting() => value.forgotten(),
      value => value.clone(),
    }
  }

  /// What reading an attribute gives when the class holds a descriptor of `kind` around
  /// `function` under its name, read through `class` or an object of it. A property is read
  /// where the read can run its getter; anywhere else nothing is said of it.
  fn through_descriptor(kind: DescriptorKind, function: &Ty, class: Option<Ty>) -> Ty {
    match (kind, class) {
      (DescriptorKind::Static, _) => function.clone(),
      (DescriptorKind::Class, Some(class)) => Ty::BoundMethod {
        receiver: Box::new(class),
        function: Box::new(function.clone()),
      },
      _ => Ty::External,
    }
  }

  /// For `super(class, obj).attr`, where the first class after `class` in the order of `obj`'s
  /// class that has `attr` holds a property there: `obj`, and the property's getter, which
  /// `super` calls with `obj` (builtin `super`, data model 3.3.2.3).
  fn super_property_getter(&self, object: &Ty, attr: &str) -> Option<(Ty, Ty)> {
    let Ty::Super { class, receiver } = object else {
      return None;
    };
    let actual = self.class_of(receiver)?;
    let found = self.classes[actual]
      .mro
      .iter()
      .skip_while(|c| *c != class)
      .skip(1)
      .find_map(|class| self.classes[*class].attrs.get(attr))?;
    match found {
      Ty::Descriptor(DescriptorKind::Property(..), getter) => Some(((**receiver).clone(), (**getter).clone())),
      _ => None,
    }
  }

  /// Function `id` as a value, as its `def` last made it, or `None` for no function.
  fn function_or_none(&self, id: Option<usize>) -> Ty {
    match id {
      Some(id) => self.function_values.get(&id).cloned().unwrap_or(Ty::External),
      None => Ty::None,
    }
  }

  /// The name `class` was defined under.
  fn class_name(&self, class: usize) -> String {
    self.classes[class].name.clone()
  }

  /// What reading the property `attr` with getter `getter` on `object` gives: the getter
  /// runs, and, where it may raise `AttributeError`, so may the class's `__getattr__`.
  pub(super) fn read_property(&mut self, object: &Ty, attr: &str, getter: &Ty) -> Ty {
    let Ty::Function { id, .. } = getter else {
      return Ty::External;
    };
    let id = *id;
    // A declared object may be of a subclass with another getter, which gives what this one is
    // declared to, whatever has been written into it.
    if self.scope.heap.is_of_declared_class(object) {
      self.run_unseen(id);
      return self.unseen_return(id, false);
    }
    self.or_getattr(object, attr, |this| {
      match this.call_value(id, vec![object.clone()]) {
        Some(value) => value,
        None => {
          this.run_unseen(id);
          this.escape(object);
          this.unseen_return(id, false)
        }
      }
    })
  }

  /// `read`, which reads `attr` from `object` through a property's getter or a descriptor's
  /// `__get__`: where what it runs may raise `AttributeError` (it never returns, or reaches a
  /// `raise` that may be one) and the object's class has a `__getattr__` of the project's,
  /// Python answers with that instead (3.3.2), on a path of its own, joined with the read's.
  /// (`AttributeError` raised by code not followed, or by a failing operation rather than a
  /// `raise`, is not looked for.)
  pub(super) fn or_getattr(
    &mut self,
    object: &Ty,
    attr: &str,
    read: impl FnOnce(&mut Self) -> Ty,
  ) -> Ty {
    let hook = match self.load(object) {
      Ty::Instance { class, .. } if !is_dunder(attr) && !self.classes[class].reads_hooked => {
        match self.class_attribute(class, "__getattr__") {
          Some(Ty::Function { id, .. }) => Some(*id),
          _ => None,
        }
      }
      _ => None,
    };
    let Some(hook) = hook else {
      return read(self);
    };
    let outer = self.raised.replace(Vec::new());
    let value = read(self);
    let raised = std::mem::replace(&mut self.raised, outer).unwrap_or_default();
    if value != Ty::Never && raised.iter().all(|kind| *kind == Raised::Other) {
      return value;
    }
    let returned = self.scope.clone();
    let answered = self
      .call_value(hook, vec![object.clone(), Ty::Str(Some(attr.into()))])
      .unwrap_or(Ty::External);
    if value == Ty::Never {
      return answered;
    }
    let fallen_back = std::mem::replace(&mut self.scope, returned);
    self.scope.merge_as(fallen_back, Cause::Ordinary(self.depth()));
    self.scope.leave_conditions(self.depth());
    Ty::union([value, answered])
  }

  /// Whether `value`, a value a class holds, is an object of a class of the standard library
  /// that defines `__get__`: a descriptor that answers reads through the class's objects.
  fn stub_descriptor(&self, value: &Ty) -> bool {
    let Ty::StubInstance(stub, _) = self.scope.heap.load(value) else {
      return false;
    };
    let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
      return false;
    };
    !matches!(
      self.stdlib.instance_member(source, class, "__get__"),
      crate::stubs::InstanceMember::Missing
    )
  }

  /// Whether an object of type `declared`, or one it may be, held by a class answers reads through
  /// the class's objects: its class has `__get__` (3.3.2.2), or says so to type checkers.
  fn answers_reads(&self, declared: &Ty) -> bool {
    match declared {
      Ty::Union(members) => members.iter().any(|member| self.answers_reads(member)),
      Ty::Instance { class, .. } => {
        self.class_attribute(*class, "__get__").is_some()
          || self.classes[*class].mro.iter().any(|base| self.classes[*base].says_get)
      }
      other => self.stub_descriptor(other),
    }
  }

  /// Whether `value`, held by a class, is or may be an object whose own class, one of the
  /// project's, has a `__get__` of its own, which answers reads through the class too.
  fn read_by_get_through_class(&self, value: &Ty) -> bool {
    match value {
      Ty::Union(members) => members.iter().any(|member| self.read_by_get_through_class(member)),
      other => other
        .undeclared()
        .0
        .instance_class()
        .is_some_and(|class| self.class_attribute(class, "__get__").is_some()),
    }
  }

  /// The function of the `functools.cached_property` that reading `attr` on `object` runs:
  /// the class holds one under the name, and the object has no value of its own under it yet,
  /// which, the descriptor not being a data descriptor, would come first.
  pub(super) fn cached_getter(&self, object: &Ty, attr: &str) -> Option<Ty> {
    let Ty::Instance { class, attrs, .. } = self.load(object) else {
      return None;
    };
    if self.classes[class].reads_hooked || attrs.contains_key(attr) {
      return None;
    }
    match self.class_attribute(class, attr)? {
      Ty::Descriptor(DescriptorKind::Cached, function) => Some((**function).clone()),
      _ => None,
    }
  }

  /// Reading `attr` through `object` where it is a `functools.cached_property` of `getter`:
  /// the function is called with the object, and what it gives is kept in the object's
  /// `__dict__` under the name, where the next read finds it.
  pub(super) fn read_cached(&mut self, object: &Ty, attr: &str, getter: &Ty) -> Ty {
    let value = self.read_property(object, attr, getter);
    if value != Ty::Never && !self.scope.heap.is_declared(object) {
      self.write_attribute(object, attr, &value, true);
    }
    value
  }

  /// The getter of the property that reading `attr` on `object` goes through, if the class
  /// of `object` has one under that name. A property comes before what the object itself has.
  pub(super) fn property_getter(&self, object: &Ty, attr: &str) -> Option<Ty> {
    // Read from a class, a property of its metaclass, which comes before what the class has.
    if let Ty::Class { id, .. } = object {
      return match self.metaclass_data_descriptor(*id, attr)? {
        Ty::Descriptor(DescriptorKind::Property(..), getter) => Some(*getter),
        _ => None,
      };
    }
    let Ty::Instance { class, .. } = self.load(object) else {
      return None;
    };
    if self.classes[class].reads_hooked {
      return None;
    }
    match self.class_attribute(class, attr)? {
      Ty::Descriptor(DescriptorKind::Property(..), getter) => Some((**getter).clone()),
      _ => None,
    }
  }

  fn bind_method(receiver: &Ty, found: &Ty) -> Ty {
    match found {
      function @ Ty::Function { .. } => Ty::BoundMethod {
        receiver: Box::new(receiver.clone()),
        function: Box::new(function.clone()),
      },
      value => value.clone(),
    }
  }

  /// The type of `object.attr`, or `None` when `object` certainly has no such attribute.
  /// Whether the base `expr` of a class statement is worked out where the statement is, not
  /// named: something other than a name or a chain of attributes of one, or one whose name is
  /// a variable of the function the statement is in. A name bound in a module (a class
  /// imported from a library not followed, say) is a class from outside, not one of the
  /// project's.
  fn base_worked_out_here(&self, expr: ExprId) -> bool {
    let mut at = expr;
    loop {
      match &self.module.exprs[at] {
        Expr::Attribute { object, .. } => at = *object,
        Expr::Name(name) => {
          return self.fn_stack.len() > 1 && self.scope.current_frame().vars.contains_key(name.as_str());
        }
        _ => return true,
      }
    }
  }

  /// What `__name__` of function `id` of the project holds: the name its definition has,
  /// unless something may have given it another: a write of `__name__` on it that was
  /// followed, `functools.wraps`, or code not followed that has hold of it.
  /// The `__dict__` of the function `ty` is, or of the function of the method `ty` is,
  /// where it is known which run of its `def` made it.
  pub(super) fn function_dict(ty: &Ty) -> Option<ObjectRef> {
    match ty {
      Ty::Function { dict, .. } => *dict,
      Ty::BoundMethod { function, .. } => Self::function_dict(function),
      _ => None,
    }
  }

  /// Whether code not followed may have set or deleted attributes on the function `ty` is (or
  /// the function of the method `ty` is): it was handed to such code, or held by a module that
  /// was.
  fn function_attrs_unseen(&self, ty: &Ty) -> bool {
    match ty {
      Ty::Function { id, .. } => self.functions[*id].released || self.functions[*id].attrs_lost,
      Ty::BoundMethod { function, .. } => self.function_attrs_unseen(function),
      _ => false,
    }
  }

  /// What the `__dict__` of the function `ty` is (or of the function of the method `ty` is)
  /// holds under `attr`: what was set there, on every path or on some (then the read raises
  /// `AttributeError` on the others). `None` where it does not say: nothing is there, or what
  /// it holds is not known.
  fn function_dict_entry(&self, ty: &Ty, attr: &str) -> Option<Ty> {
    let dict = Self::function_dict(ty)?;
    if self.function_attrs_unseen(ty) {
      return Some(Ty::External);
    }
    let contents = self.scope.heap.contents(dict);
    match contents.entries() {
      Some(entries) => entries
        .get(&ty::Key::Str(attr.into()))
        .map(|entry| entry.value.clone()),
      // Given up on: anything may have been set there.
      None => Some(Ty::External),
    }
  }

  /// Whether the `__dict__` of the function `ty` is (see [`TyCheck::function_dict_entry`])
  /// holds `attr`, as far as known: certainly, on some paths only (`None`), or not at all.
  pub(super) fn function_dict_has(&self, ty: &Ty, attr: &str) -> Option<Option<bool>> {
    let dict = Self::function_dict(ty)?;
    if self.function_attrs_unseen(ty) {
      return Some(None);
    }
    let contents = self.scope.heap.contents(dict);
    Some(match contents.entries() {
      Some(entries) => match entries.get(&ty::Key::Str(attr.into())) {
        Some(entry) if entry.present => Some(true),
        Some(_) => None,
        None => Some(false),
      },
      None => None,
    })
  }

  fn function_name(&self, id: usize) -> Ty {
    let info = &self.functions[id];
    match info.renamed || info.released {
      true => Ty::External,
      false => Ty::Str(Some(info.def.name.clone().into())),
    }
  }

  /// `type.__new__`, as its stub says, as a value: the static method that makes a class.
  pub(super) fn type_new_value(&self) -> Option<Ty> {
    match self.stdlib.class_named("builtins", "type")? {
      crate::stubs::StubItem::Class {
        name,
        source,
        module,
        class,
      } => self
        .stdlib
        .class_member(&source, module, &name, class, "__new__")
        .map(|member| self.stdlib.value(member)),
      crate::stubs::StubItem::Function { .. } => None,
    }
  }

  /// The class of the dict `object` is, where it is of one the standard library builds on
  /// `dict` (see `TyCheck::dict_kinds`): `None` for a `dict`, or anything else; `Some(None)`
  /// for one whose class is not known.
  pub(super) fn dict_class(&self, object: &Ty) -> Option<Option<Ty>> {
    let Ty::Ref(object) = object.undeclared().0 else {
      return None;
    };
    let kind = self.dict_kinds.get(&object.id)?;
    Some(kind.class.and_then(|name| {
      let (module, class) = name.rsplit_once('.')?;
      let class = self.stdlib.class_named(module, class)?;
      Some(self.stdlib.value(class))
    }))
  }

  /// The class `value` is, where it may as well be one that inherits from it: `cls`, in a body gone
  /// through as it is declared. Elsewhere a class that is not proven is still that class.
  pub(super) fn perhaps_inheriting<'t>(&self, value: &'t Ty) -> Option<&'t Ty> {
    match value {
      Ty::Declared(held) if self.as_declared && matches!(**held, Ty::Class { .. }) => Some(held),
      _ => None,
    }
  }

  /// Whether `attr` of `class`, a class taken on trust to be that or one that inherits from it, is a
  /// method, which is taken to be the one `class` has. Anything else another may have instead, and
  /// may have what `class` does not.
  fn is_method_of_declared(&self, class: &Ty, attr: &str) -> bool {
    let Ty::Class { id, .. } = class else {
      return false;
    };
    let method = match self.class_attribute(*id, attr) {
      Some(Ty::Descriptor(kind, _)) => matches!(kind, DescriptorKind::Static | DescriptorKind::Class),
      found => matches!(found, Some(Ty::Function { .. })),
    };
    method && self.metaclass_data_descriptor(*id, attr).is_none()
  }

  /// The class of `object`, an instance of a class of the project that was given up on: its
  /// class is still known (only assigning `__class__` changes that, and the project does not).
  pub(super) fn given_up_instance_class(&self, object: &Ty) -> Option<usize> {
    match object {
      Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) if !self.class_reassigned && !self.classes[*class].reads_hooked => Some(*class),
      _ => None,
    }
  }

  fn lookup_attribute(&self, object: &Ty, attr: &str) -> Option<Ty> {
    if let Some(held) = self.perhaps_inheriting(object)
      && !self.is_method_of_declared(held, attr)
    {
      return Some(Ty::External);
    }
    // Not there on some path (a class attribute set on one path only): there the read
    // raises, and elsewhere it is what was there.
    self
      .lookup_attribute_held(object, attr)
      .map(|found| found.without_absent().unwrap_or(found))
  }

  /// [`TyCheck::lookup_attribute`], with what may not be there kept as [`Ty::Absent`].
  fn lookup_attribute_held(&self, object: &Ty, attr: &str) -> Option<Ty> {
    // A method is bound to the object itself, not to a copy of what it holds.
    let held = self.load(object);
    // A dict of a class built on `dict`: its class, and a `defaultdict`'s factory, `None`
    // where it was given none.
    if let Some(class) = self.dict_class(object) {
      match attr {
        "__class__" => return Some(class.unwrap_or(Ty::External)),
        "default_factory" if let Ty::Ref(dict) = object.undeclared().0 => {
          let kind = &self.dict_kinds[&dict.id];
          if kind.class == Some("collections.defaultdict") {
            return Some(kind.factory.clone().unwrap_or(Ty::None));
          }
        }
        _ => {}
      }
    }
    // An object built on `classmethod` or `staticmethod`: its `__func__` is the function it
    // holds, unless a class of the project defines the name.
    if attr == "__func__"
      && let Ty::Instance { class, attrs, .. } = &held
      && self.classes[*class].wraps_function.is_some()
      && !self.classes[*class].reads_hooked
      && self.class_attribute(*class, attr).is_none()
    {
      return Some(attrs.get(HELD_FUNCTION).cloned().unwrap_or(Ty::External));
    }
    // An object whose contents were forgotten is still of its class, and its methods are
    // still the class's: what it holds of its own hides values, not methods.
    // What `functools.partial` made: the function it calls and the arguments it calls it with
    // first. Its `keywords` is a dict of its own, which is not followed.
    if let Ty::Made(stub, made_with) = &held
      && &*stub.name == "functools.partial"
      && matches!(attr, "func" | "args")
    {
      let (function, args, _) = call::partial_parts((**made_with).clone());
      return Some(if attr == "func" { function } else { Ty::Tuple(args) });
    }
    if held == Ty::External
      && !self.class_reassigned
      && let Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) = object
      && !self.classes[*class].reads_hooked
      && attr == "__class__"
    {
      return Some(self.class_as_value(*class));
    }
    // Calling the object looks `__call__` up on its type, not on the object (data model 3.3.10).
    if held == Ty::External
      && !self.class_reassigned
      && let Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) = object
      && !self.classes[*class].reads_hooked
      && (!is_dunder(attr) || attr == crate::ty::CALL)
    {
      return Some(match self.class_attribute(*class, attr) {
        Some(found @ Ty::Function { .. }) => {
          self.note_perhaps_hidden(object);
          self.class_value(object, found)
        }
        _ => Ty::External,
      });
    }
    match &held {
      Ty::Instance {
        class,
        name: _,
        attrs,
        partial,
        ..
      } => {
        if self.classes[*class].reads_hooked {
          return Some(Ty::External);
        }
        if attr == "__class__" {
          return Some(self.class_as_value(*class));
        }
        // A property answers before anything the object has under the name. Its getter is
        // run where the attribute is read; here, nothing is said of what it gives.
        if let Some(Ty::Descriptor(DescriptorKind::Property(..), _)) =
          self.class_attribute(*class, attr)
        {
          return Some(Ty::External);
        }
        if let Some(ty) = attrs.get(attr) {
          // Not set on some path: there, the read finds what the class has, or raises.
          let Some(present) = ty.without_absent() else {
            return Some(ty.clone());
          };
          return Some(match self.class_attribute(*class, attr) {
            Some(found) => Ty::union([present, self.class_value(object, found)]),
            None if self.is_opaque(*class) || is_dunder(attr) => {
              Ty::union([present, Ty::External])
            }
            None => present,
          });
        }
        match self.class_attribute(*class, attr) {
          // The object may have an attribute of its own under the name, which hides a value
          // the class has (though not, as far as the checker follows, a method: a function, a
          // `staticmethod` or a `classmethod`, each a descriptor without `__set__`, 3.3.2.2).
          Some(found)
            if *partial
              && !matches!(
                found,
                Ty::Function { .. } | Ty::Descriptor(DescriptorKind::Static | DescriptorKind::Class, _)
              ) =>
          {
            Some(Ty::External)
          }
          // A method gives objects something else under the name, which is found first.
          Some(_) if *partial && self.hidden_by_own(*class, attr) => Some(Ty::External),
          Some(found) => {
            if *partial {
              self.note_perhaps_hidden(object);
            }
            Some(self.class_value(object, found))
          }
          None if !is_dunder(attr)
            && let Some(method) = self.library_method(object, *class, attr) =>
          {
            Some(method)
          }
          None if self.is_opaque(*class) || *partial || is_dunder(attr) => Some(Ty::External),
          None => None,
        }
      }
      // Through the class itself a method is a plain function: `Base.method(self, ...)`.
      // Classes have attributes of their own too (`__name__`, `mro`), so a miss is not an error.
      // These take the class, not an instance, without being marked as class methods.
      // What made a class, or the class of a builtin value (3.3.3.3), unless a metaclass of
      // the project answers for it.
      Ty::Class { id, .. }
        if attr == "__class__"
          && self.metaclass_data_descriptor(*id, attr).is_none()
          && let Some(class) = self.class_of_value(&held) =>
      {
        Some(class)
      }
      Ty::Stub(_)
      | Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::List(..)
      | Ty::Set(_)
      | Ty::Dict { .. }
      | Ty::Range(_)
        if attr == "__class__"
          && let Some(class) = self.class_of_value(&held) =>
      {
        Some(class)
      }
      Ty::Class { .. } if IMPLICIT_CLASS_METHODS.contains(&attr) => Some(Ty::External),
      Ty::Class { id, .. } if self.class_lacks(*id, attr) => None,
      // A data descriptor of its metaclass comes first: a property's getter is run where the
      // read is (see `property_getter`), anything else is not followed.
      Ty::Class { id, .. } if self.metaclass_data_descriptor(*id, attr).is_some() => {
        Some(Ty::External)
      }
      Ty::Class { id, .. } => Some(match self.class_attribute(*id, attr) {
        // A property, or a `cached_property`, read through its class is itself (3.3.2.3).
        Some(found @ Ty::Descriptor(DescriptorKind::Property(..) | DescriptorKind::Cached, _)) => {
          found.clone()
        }
        Some(Ty::Descriptor(kind, function)) => {
          Self::through_descriptor(*kind, function, Some(held.clone()))
        }
        // An object of another descriptor's class: what its `__get__` gives for the class
        // (3.3.2.2), not the object.
        Some(value) if self.read_by_get_through_class(value) => Ty::External,
        Some(value) if self.scope.is_forgetting() && !matches!(value, Ty::Function { .. }) => {
          value.forgotten()
        }
        Some(function @ Ty::Function { id, .. }) => {
          // Reached through the class, it can be called on anything at all.
          self.unbound.borrow_mut().insert(*id);
          function.clone()
        }
        Some(value) => value.clone(),
        // What the class's metaclass has, bound to the class.
        None => match self.metaclass_attribute(*id, attr) {
          Some(found) => Self::bind_method(&held, &found),
          None => Ty::External,
        },
      }),
      // `super(C, cls)` with a class: what the first class after `C` in `cls`'s own order has,
      // as reading it through the class gives it (data model 3.3.2.3): a plain function as it
      // is (`__new__` among them, static without saying so), a class method bound to `cls`,
      // a static method's function. Where none of the project's has it, a metaclass's
      // `__new__` is `type.__new__`, which makes the class.
      Ty::Super { class, receiver } if let Some(after) = self.super_class_order(*class, receiver) => {
        let Ty::Class { id: actual, .. } = receiver.undeclared().0 else {
          unreachable!()
        };
        let info = &self.classes[*actual];
        let found = after.iter().find_map(|class| self.classes[*class].attrs.get(attr));
        match found {
          Some(Ty::Descriptor(DescriptorKind::Class, function)) => Some(Ty::BoundMethod {
            receiver: receiver.clone(),
            function: function.clone(),
          }),
          Some(Ty::Descriptor(DescriptorKind::Static, function)) => Some((**function).clone()),
          Some(found @ (Ty::Function { .. } | Ty::Descriptor(..))) => Some(found.clone()),
          // A value of any other kind, unless it may be a descriptor of its own.
          Some(found) => match self.class_of(found) {
            Some(of) if self.class_attribute(of, "__get__").is_some() => Some(Ty::External),
            _ => Some(found.clone()),
          },
          None if attr == "__new__" && info.metatype => {
            Some(self.type_new_value().unwrap_or(Ty::External))
          }
          None if info.outside || self.is_opaque(*actual) || is_dunder(attr) => Some(Ty::External),
          // Where a body is gone through as it is declared, the class may be one that inherits from
          // others besides.
          None if self.as_declared => Some(Ty::External),
          None => None,
        }
      }
      Ty::Super { class, receiver } => {
        let Some(actual) = &self.class_of(receiver) else {
          return Some(Ty::External);
        };
        // The classes after `class` in the order of the object the method was called on,
        // which is not necessarily `class`'s own order.
        let info = &self.classes[*actual];
        let after = info.mro.iter().skip_while(|c| *c != class).skip(1);
        let found = after
          .into_iter()
          .find_map(|class| self.classes[*class].attrs.get(attr));
        match found {
          Some(Ty::Descriptor(kind, function)) => {
            let class = Ty::Class {
              id: *actual,
              name: self.class_name(*actual).into(),
            };
            Some(Self::through_descriptor(*kind, function, Some(class)))
          }
          // A descriptor of the project's, which its `__get__` answers for (3.3.2.4).
          Some(found) if self.class_of(found).is_some_and(|of| self.class_attribute(of, "__get__").is_some()) => {
            Some(Ty::External)
          }
          Some(found) => Some(Self::bind_method(receiver, found)),
          // `object` supplies `__init__` and the like.
          None if self.is_opaque(*actual) || is_dunder(attr) => Some(Ty::External),
          // Where a body is gone through as it is declared, the object may be of a class that
          // inherits from others besides, which come after this one in its order.
          None if self.as_declared && self.after_in_a_subclass(*class, *actual, attr) => Some(Ty::External),
          None => None,
        }
      }
      // A function of the project's is named what its definition is (`<lambda>` for a
      // lambda), unless something gave it another name (see `function_name`).
      Ty::Function { id, .. } if attr == "__name__" => Some(self.function_name(*id)),
      // What `functools.lru_cache` wraps, under the name it gives it.
      Ty::Function { id, .. } if attr == "__wrapped__" && self.functions[*id].cached => {
        Some(object.clone())
      }
      // What is set on a function is in its `__dict__`, read through the function or a method
      // bound to it.
      Ty::Function { .. } | Ty::BoundMethod { .. }
        if !FUNCTION_SLOTS.contains(&attr)
          && let Some(found) = self.function_dict_entry(&held, attr) =>
      {
        Some(found)
      }
      Ty::BoundMethod { function, .. }
        if attr == "__name__" && matches!(**function, Ty::Function { .. }) =>
      {
        let Ty::Function { id, .. } = &**function else {
          unreachable!()
        };
        Some(self.function_name(*id))
      }
      // What a descriptor object holds: a property's functions, a static or class method's,
      // a `cached_property`'s (builtin `property`, `staticmethod`, `classmethod`).
      Ty::Descriptor(kind, function) => Some(match (kind, attr) {
        (DescriptorKind::Property(..), "fget") => (**function).clone(),
        (DescriptorKind::Property(setter, _), "fset") => self.function_or_none(*setter),
        (DescriptorKind::Property(_, deleter), "fdel") => self.function_or_none(*deleter),
        (DescriptorKind::Static | DescriptorKind::Class, "__func__") => (**function).clone(),
        (DescriptorKind::Cached, "func") => (**function).clone(),
        _ => Ty::External,
      }),
      // A coroutine: what its class has, and nothing else.
      Ty::Made(stub, _) if object.is_coroutine() => {
        let made = Ty::StubInstance(stub.clone(), Vec::new());
        match is_dunder(attr) || self.stub_lacks(&made, attr).is_none() {
          true => Some(self.stub_instance_attribute(stub, &[], attr)),
          false => None,
        }
      }
      // `None` has only the attributes every object has, declared to be there too.
      Ty::None if !is_dunder(attr) => None,
      Ty::Declared(inner) if **inner == Ty::None && !is_dunder(attr) => None,
      Ty::Duck(attrs) => Some(attrs.get(attr).map_or(Ty::External, |attr| attr.ty.clone())),
      Ty::Module(module) if self.module_lacks(module, attr) => None,
      Ty::Module(module) => Some(self.module_attribute(module, attr)),
      // What an object of a class of the standard library has, as its stub says.
      Ty::StubInstance(stub, arguments) => {
        Some(self.stub_instance_attribute(stub, arguments, attr))
      }
      // A string's methods are `str`'s, as its stub declares them (what a string written out
      // gives is worked out where the method is called: see `fold_str_method`).
      Ty::Str(_) | Ty::StrAround(_) if !is_dunder(attr) => Some(match self.stub_object("builtins", "str") {
        Ty::StubInstance(stub, arguments) => self.stub_instance_attribute(&stub, &arguments, attr),
        _ => Ty::External,
      }),
      // A class method or static method of a class of the standard library.
      Ty::Stub(stub) => Some(match &*self.stdlib.get(stub.id) {
        crate::stubs::StubItem::Class {
          name,
          source,
          module,
          class,
        } => self
          .stdlib
          .class_member(source, module, name, class, attr)
          .map_or(Ty::External, |member| self.stdlib.value(member)),
        crate::stubs::StubItem::Function { .. } => Ty::External,
      }),
      Ty::Union(members) => {
        let found: Vec<Ty> = members
          .iter()
          .filter_map(|member| self.lookup_attribute(member, attr))
          .collect();
        if found.is_empty() {
          None
        } else if found.len() < members.len() && !members.iter().any(|member| member.undeclared().0 == &Ty::None) {
          // Missing on some paths only. Paths are often correlated in ways we do not track, so
          // this is not reported.
          Some(Ty::External)
        } else {
          // Where one of them is `None`, which has none of it, the read raises on those paths
          // (3.3.2): it gives what the others have where it goes on. That it may raise is not
          // reported (see `type::maybe-missing-attribute`).
          Some(Ty::union(found))
        }
      }
      // TODO: attributes of builtin types and of classes themselves.
      _ => Some(Ty::External),
    }
  }

  /// Whether `object` is one of a class of the project whose contents were forgotten, and neither
  /// what is left of them nor its class has `attr`.
  fn only_forgotten(&self, object: &Ty, attr: &str) -> bool {
    let Ty::Ref(ObjectRef {
      kind: ObjectKind::Instance(class),
      ..
    }) = object.undeclared().0
    else {
      return false;
    };
    let forgotten = match self.load(object) {
      Ty::External => true,
      Ty::Instance { attrs, partial, .. } => partial && !attrs.contains_key(attr),
      _ => false,
    };
    forgotten && self.class_attribute(*class, attr).is_none()
  }

  fn attribute_ty(&mut self, object: &Ty, attr: &str, span: TextRange) -> Ty {
    self.lookup_attribute(object, attr).unwrap_or_else(|| {
      self.missing_for_now = self
        .class_of(object)
        .is_some_and(|class| self.set_in_a_method(class, attr));
      self.error(
        Rule::MissingAttribute,
        format!("`{}` has no attribute `{attr}`", self.show(object)),
        span,
      );
      self.missing_for_now = false;
      Ty::Error
    })
  }

  /// Whether the body of `function` sets `attr` on its first parameter.
  pub(super) fn sets_on_first(&self, function: &FuncInfo<'m>, attr: &str) -> bool {
    let class = function.class.map_or("", |class| self.classes[class].name.as_str());
    let mut stores = function.def.on_first.stores.iter();
    stores.any(|stored| mangled(class, stored) == attr)
  }

  /// Notes that a method of the class of `object` is taken to be what the object has under its
  /// name, where the object may have something else there, which is found first (3.3.2): it was
  /// in the hands of code that is not followed, or given attributes under names not known. What
  /// is declared of an object is not proven anyway, and says so itself.
  fn note_perhaps_hidden(&self, object: &Ty) {
    let declared = self.scope.heap.is_declared(object) && !self.scope.heap.kept_after_handed_on(object);
    if !declared && self.relied_on_unseen.get().is_none() {
      self.relied_on_unseen.set(Some(PERHAPS_HIDDEN_NOTE));
    }
  }

  /// Whether a method that may have run on an object of `class`, its own, inherited or of a class
  /// that inherits from it, sets `attr` on it. Only once every class is known.
  fn hidden_by_own(&self, class: usize, attr: &str) -> bool {
    if self.methods_of.is_none() || !self.set_on_first.contains(attr) {
      return false;
    }
    let related = |owner: usize| self.classes[class].mro.contains(&owner) || self.classes[owner].mro.contains(&class);
    self
      .functions
      .iter()
      .any(|info| info.class.is_some_and(related) && self.sets_on_first(info, attr))
  }

  /// Whether some class that inherits from `actual` has `attr` in what comes after `class` in its
  /// order, or may have, where that is not all known.
  fn after_in_a_subclass(&self, class: usize, actual: usize, attr: &str) -> bool {
    let subclasses = (0..self.classes.len()).filter(|sub| self.classes[*sub].mro.contains(&actual));
    subclasses.into_iter().any(|sub| {
      let mut after = self.classes[sub].mro.iter().skip_while(|other| **other != class).skip(1);
      self.is_opaque(sub) || after.any(|other| self.classes[*other].attrs.contains_key(attr))
    })
  }

  /// Whether a method of `class`, or of a class it inherits from, sets `attr` on its object.
  /// Whether a method of `class`, or of a class it inherits from, may set attributes on its
  /// object under names not written out (`self.__dict__.update(kwargs)`, `setattr(self, name,
  /// value)`): any attribute may be there.
  fn sets_by_name_in_a_method(&self, class: usize) -> bool {
    let mro = &self.classes[class].mro;
    self
      .functions
      .iter()
      .any(|info| info.class.is_some_and(|owner| mro.contains(&owner)) && info.def.on_first.dynamic)
  }

  fn set_in_a_method(&self, class: usize, attr: &str) -> bool {
    let mro = &self.classes[class].mro;
    self.functions.iter().any(|info| {
      info.class.is_some_and(|owner| mro.contains(&owner)) && self.sets_on_first(info, attr)
    })
  }
}

/// What each attribute name is given, where `modules` set it on something other than `self`, if
/// every place gives it a literal (see [`TyCheck::assigned_literals`]).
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
  let mut star = false;
  for module in modules {
    mentioned.extend(module.mentioned_names.iter().map(String::as_str));
    star |= !module.names.star_imports.is_empty();
  }
  modules
    .iter()
    .map(|module| {
      module
        .only_read
        .iter()
        .filter(|name| !mentioned.contains(name.as_str()) && (!star || hir::is_private(name)))
        .cloned()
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

fn steady_names(modules: &[Module], index: &ProjectIndex) -> Vec<Vec<String>> {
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
    return vec![Vec::new(); modules.len()];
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
