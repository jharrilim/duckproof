//! High-level IR for the subset of Python the checker understands.
//!
//! Parsing is delegated to Ruff's parser; [`lower`] turns its AST into an arena-backed tree that
//! the type checker walks. Anything not modelled yet lowers to [`Stmt::Unsupported`] /
//! [`Expr::Unsupported`], which the checker treats as "unknown" rather than as an error, so new
//! syntax can be supported one construct at a time.

mod annotation;
mod binds;
mod dataclass;
mod held;
mod load;
mod lower;
mod names;
mod only_read;
mod patterns;
mod relative;
mod stubs;

use diagnostics::{TextRange, TextSize};
use la_arena::{Arena, Idx};

pub use binds::AttrLiteral;
pub use annotation::{Annotation, LiteralValue, last, TYPING_MODULES};
pub use load::LoadStep;
pub use lower::{lower, lower_stub, lower_with_siblings};
pub use only_read::{OnlyRead, answers_reads};
pub use names::{BuiltinsAdder, FromImport, ImportedModule, NameFacts, NamedBy, Unresolved, builtin_names, is_builtin, is_private};
pub use stubs::{StubFacts, stub_facts};

pub type ExprId = Idx<Expr>;

#[derive(Debug, Default)]
pub struct Module {
  pub exprs: Arena<Expr>,
  /// Source range of each expression, indexed in allocation order alongside `exprs`.
  spans: Vec<TextRange>,
  pub body: Vec<Stmt>,
  /// Module-level names bound by more than one statement, or assigned through `global` in a
  /// function: what they hold when a function runs is not what they hold where it is defined.
  pub rebound_names: Vec<String>,
  /// Those of [`Module::rebound_names`] that only module-level statements bind, each with where the last
  /// that does ends. What such a name holds from there on is what it holds for good.
  pub last_bound: Vec<(String, diagnostics::TextSize)>,
  /// The names functions rebind outside themselves, through `global` or `nonlocal`.
  pub rebound_by_functions: Vec<String>,
  /// Every name a module-level statement binds, anywhere in the module. A name that is not
  /// bound yet where it is used may be by the time a function using it runs.
  pub bound_names: Vec<String>,
  /// Every attribute name the file assigns or deletes on anything (`x.name = ...`), wherever
  /// in it: what a class has under such a name may have been replaced on an object.
  pub assigned_attributes: Vec<String>,
  /// The same, not counting those assigned on `self`: what may be given to a class or module
  /// rather than to an object.
  pub assigned_attributes_not_on_self: Vec<String>,
  /// What each of those is given, at each place it is set: a literal, or `None` for anything
  /// else (see [`AttrLiteral`]).
  pub attribute_values_not_on_self: Vec<(String, Option<AttrLiteral>)>,
  /// Where each of those is set: where the object it is set on starts, for `object.name = ...`
  /// and `object.name += ...`; `None` for any other way of setting it (`del`, `setattr`).
  pub attribute_sites_not_on_self: Vec<(String, Option<diagnostics::TextSize>)>,
  /// Those of [`Module::assigned_attributes_not_on_self`] each module-level statement holds,
  /// by its place in `body`, outside the bodies of the functions it defines (8.7: a `def` does
  /// not run its body): what it may assign on a class or module once it has run. What a
  /// function's body assigns is in [`FunctionDef::assigned_not_on_self`].
  pub assigned_not_on_self_by_statement: Vec<Vec<String>>,
  /// Those assigned on `self` other than by a method on its own first parameter: in a
  /// module-level function that takes `self`, say. They may be given to any object.
  pub assigned_on_self_outside_methods: Vec<String>,
  /// Every name bound in the body of a function or class, anywhere in the file: in there, the
  /// name does not mean what it means at module level.
  pub nested_bound_names: Vec<String>,
  /// Whether it defines a coroutine function, anywhere in it.
  pub defines_coroutines: bool,
  /// The comments that ask for what is found on their line not to be reported.
  pub ignores: Vec<diagnostics::Ignore>,
  /// The `# type: ignore` comments.
  pub type_ignores: diagnostics::TypeIgnores,
  /// Which names the file binds, and which it reads that nothing binds.
  pub names: NameFacts,
  /// Every import in the file, wherever in it.
  pub imports: Vec<ModuleImport>,
  /// The file did not parse cleanly (Python 2 syntax, say): parts of it are missing from what
  /// was lowered, so what a function binds is not known from what is left.
  pub has_syntax_errors: bool,
  /// The file is Python 2: it does not parse as Python 3, and parses better as Python 2. Its
  /// Python 2 forms are lowered as the Python 3 code that does the same (`print x` as
  /// `print(x)`).
  pub python2: bool,
  /// The type aliases the module defines at its top level, in an `if` or `try` too
  /// (`Data = int | str`, `Handler = Callable[[Event], None]`, `X: TypeAlias = int | str`,
  /// `type X = int | str`), each name every module-level binding of which gives it a type,
  /// with what the first says: in an annotation the name means that type.
  pub type_aliases: Vec<(String, Annotation)>,
  /// What running the module's body certainly does, in order; see [`LoadStep`].
  pub load_steps: Vec<LoadStep>,
  /// Module-level names bound once to a dict, list or set display that the file only reads
  /// from, sorted: nothing in the file changes what they hold (see `only_read`). Empty for a
  /// file that may bind or reach its names unseen (`globals()`, `exec`).
  pub only_read: Vec<OnlyRead>,
  /// The names it imports by name and only reads from, each with the attributes it reads.
  pub imports_only_read: Vec<(String, Vec<String>)>,
  /// Every attribute name the file uses, every name it imports by name, and every string
  /// literal that is an identifier, sorted: how it may reach another module's names.
  pub mentioned_names: Vec<String>,
  /// The keys `del object[key]` deletes, anywhere in the file.
  pub deleted_keys: Vec<ExprId>,
  /// The last part of the name of each module, and the name of each class, the file imports and may use as
  /// a value, other than by reading an attribute from it or calling it: passed on, or held by something. Every attribute used so is among them
  /// (`package.module`), and `*` where it gets at modules some other way.
  pub modules_as_values: Vec<String>,
  /// Module-level names bound by one statement that runs once (not in a module-level loop),
  /// never deleted, and bound again by no function (`global`): unless another file sets them
  /// (`module.NAME = ...`, by a string naming them), they hold whenever a function body runs
  /// what that statement gave them. Sorted. Empty for a file that may bind its names unseen.
  pub bound_once: Vec<String>,
  /// The names its string literals may name an attribute by (see `only_read::names_in_strings`).
  pub names_in_strings: Vec<String>,
  /// The classes whose bodies are being lowered, innermost last.
  class_stack: Vec<String>,
  /// What is being lowered is a class body itself, not a function in one: a name it binds or
  /// reads is mangled like an attribute.
  in_class_body: bool,
  /// How many temporaries nested unpacking has named so far (see `Module::unpacking`).
  temporaries: u32,
  /// The temporaries of a `match` that hold what reading an attribute gave, each with that read:
  /// what a pattern finds of one is found of the attribute, for as long as it holds that.
  pub read_as: std::collections::HashMap<String, ExprId>,
  /// The builtins `match` is lowered with that the module binds at its top level.
  rebound_builtins: Vec<String>,
  /// A `global` or `nonlocal` may be written in it.
  declares_outer_names: bool,
  /// Statements to come right after the one being lowered.
  after: Vec<Stmt>,
  /// For each function whose body is being lowered, innermost last: its `*args` and
  /// `**kwargs` parameters, if it uses them only to hand them on whole (see
  /// [`Expr::ForwardingCall`]). A class body inside one has neither.
  forwardable: Vec<(Option<String>, Option<String>)>,
  /// The names local to each function around the one being lowered, outermost first (see
  /// [`FunctionDef::enclosed`]).
  enclosing_locals: Vec<Vec<String>>,
  /// While the body is lowered: for each function definition of it, by where its name starts,
  /// what [`FunctionDef::assigned_not_on_self`] holds for it.
  assigned_in_defs: std::collections::HashMap<diagnostics::TextSize, Vec<String>>,
  /// While a function's body is lowered: its generator expressions held in a name and gone
  /// through once, where it holds them, by where each is written (see
  /// [`Comprehension::held_until`]).
  held_generators: std::collections::HashMap<TextRange, TextRange>,
  /// While lowering a block: the functions it has had `@overload`s of so far.
  overloads: std::collections::HashSet<String>,
}

impl Module {
  pub fn span(&self, id: ExprId) -> TextRange {
    self.spans[u32::from(id.into_raw()) as usize]
  }
}

#[derive(Debug)]
pub enum Stmt {
  /// `target = value`. Augmented assignment lowers to this too: `x += 1` is `x = x + 1`.
  Assign {
    target: AssignTarget,
    value: ExprId,
    /// Written as `target op= operand`. `value` is then the binary expression, but the object
    /// the target holds may have been changed in place rather than replaced.
    augmented: bool,
    /// What the target is declared to be, in `target: T = value`.
    annotation: Option<Annotation>,
  },
  FunctionDef(FunctionDef),
  ClassDef(ClassDef),
  Return {
    value: Option<ExprId>,
  },
  /// `if` / `elif` / `else`; an `elif` is an `If` nested in `orelse`.
  If {
    test: ExprId,
    body: Vec<Stmt>,
    orelse: Vec<Stmt>,
  },
  /// `while test`; `orelse` runs when the loop ends without `break`.
  While {
    test: ExprId,
    body: Vec<Stmt>,
    orelse: Vec<Stmt>,
  },
  /// `for target in iter`. The target is a name or a flat tuple of names. `orelse` runs when
  /// the loop ends without `break`.
  For {
    target: AssignTarget,
    iter: ExprId,
    body: Vec<Stmt>,
    orelse: Vec<Stmt>,
  },
  /// `raise value`, or with `asserted`, what an `assert` that fails does: `value` is then its
  /// message, which `AssertionError` is given.
  Raise {
    value: Option<ExprId>,
    asserted: bool,
  },
  /// `try` with its `except` clauses, `else` and `finally`. Not `except*`.
  Try {
    body: Vec<Stmt>,
    /// Names `body` may bind: what they hold when it is left part way is not known.
    binds: Vec<String>,
    handlers: Vec<ExceptHandler>,
    orelse: Vec<Stmt>,
    finalbody: Vec<Stmt>,
  },
  /// `with`, or `async with` (`is_async`), whose managers are entered with `__aenter__` and
  /// left with `__aexit__`, each awaited.
  With {
    is_async: bool,
    items: Vec<WithItem>,
    body: Vec<Stmt>,
    /// As for [`Stmt::Try`].
    binds: Vec<String>,
  },
  /// `match subject:` (8.6). The subject is evaluated once, into the temporary `held`, if there
  /// is one; without one it is a variable, which the patterns read. Each case is then tried in
  /// order, and the first that matches runs its body; if none does, nothing runs.
  Match {
    subject: ExprId,
    held: Option<String>,
    cases: Vec<MatchCase>,
  },
  Break,
  Continue,
  Pass,
  /// `target: T` with no value. It binds nothing, and says what the target will be.
  Declare {
    target: AssignTarget,
    annotation: Annotation,
  },
  /// `import a.b, c as d`
  Import(Vec<ImportAlias>),
  /// `from module import a, b as c`, with `level` leading dots. `*` is a name like any other.
  ImportFrom {
    level: u32,
    module: Option<String>,
    names: Vec<ImportAlias>,
  },
  /// `global a, b`
  Global(Vec<String>),
  /// `nonlocal a, b`
  Nonlocal(Vec<String>),
  Expr(ExprId),
  /// `del target, ...`: each target, left to right, those in a tuple or list among them.
  Delete(Vec<DeleteTarget>),
  /// A statement that is not modelled. It still runs, so the checker must forget what it knew
  /// about everything the statement may rebind or mutate.
  Unsupported {
    span: TextRange,
    /// Names the statement (including statements nested in it) may bind.
    binds: Vec<String>,
    /// Names whose attributes or items it may assign or delete.
    mutates: Vec<String>,
    /// Names it declares `global` and `nonlocal`: what it binds under those names is bound in
    /// the scope they name.
    globals: Vec<String>,
    nonlocals: Vec<String>,
    /// Names it reads other than to call them, if it may run code that is not modelled (a call,
    /// or a function definition): that code may change the objects those names hold, or keep
    /// them for later.
    reads: Vec<String>,
    /// Names it only calls directly: if they are functions, they may run now.
    calls: Vec<String>,
    /// Names it reads when nothing in it is known to run code. It still does if one of them
    /// holds an object whose class answers the syntax itself: `x in box` calls
    /// `box.__contains__`.
    operands: Vec<String>,
    /// It has a `return` in it: the function may end here.
    returns: bool,
  },
}

/// What an attribute is given where it is set.
#[derive(Debug, Clone, PartialEq)]
pub enum Given {
  None,
  /// Just what a parameter of the function was given (`self.x = x`, with `x` bound nowhere else),
  /// and whether a test around the assignment rules out its being `None` (`if x is not None:`).
  Param(String, bool),
  /// What calling this name, perhaps one reached through others, gives (`self.x = models.User(1)`),
  /// where the function binds nothing under it: a new object, if it is a class.
  Called(String),
  /// What it held, changed by an operator (`self.x += [1]`).
  Updated,
}

/// What a function body reads and sets as attributes of its first parameter, nested functions
/// that do not rebind the name included.
#[derive(Debug, Default)]
pub struct FirstParamUse {
  /// Attributes read, with where; not those read inside a `try` that catches
  /// `AttributeError` or a `with` given it (`suppress(AttributeError)`), nor `__dunder__` ones.
  pub reads: Vec<(String, TextRange)>,
  /// Attributes assigned or deleted, or set with `setattr` by a name written out.
  pub stores: Vec<String>,
  /// Those of `stores` that the body gives only once it has read them from the parameter, on every
  /// path and with nothing to catch what that raises: an object that has none never gets one here.
  pub read_first: Vec<String>,
  /// Those assigned or deleted on the parameter itself, with where that is written: one for each
  /// place, each of which is also one of `stores`.
  pub sites: Vec<(String, TextSize)>,
  /// Those assigned on the parameter itself, as written, each with where its name is; not those
  /// assigned inside a `try` that catches `AttributeError`.
  pub assigned: Vec<(String, TextRange)>,
  /// What some of those places give, where how it is written says it.
  pub given: Vec<(TextSize, Given)>,
  /// Attributes may be set by a name not written out (`setattr` with a computed name,
  /// `__dict__`, `vars`), or the parameter is bound to something else.
  pub dynamic: bool,
  /// The parameter is bound to something else (assigned, deleted, a loop's target) somewhere
  /// in the body or a function nested in it.
  pub rebound: bool,
  /// Attributes read from it in what an `if`, a `while` or a conditional expression tests.
  pub tested: Vec<String>,
  /// Attributes read, as `reads`, from a name bound once here, to what calling the parameter gives
  /// (`obj = cls(...)`): of an object of the class it is.
  pub made_reads: Vec<(String, TextRange)>,
  /// An object of the class the parameter is, or is of, is made here and bound to a name
  /// (`obj = cls(...)`, `self = cls.__new__(cls)`).
  pub makes: bool,
  /// The names called with the parameter as the first argument, not inside a `try` that catches
  /// `AttributeError`. Of a function with no named parameter, those called with its `*args`
  /// first, as what a decorator hands back in place of a method often does.
  pub first_given_to: Vec<String>,
}

/// `case pattern if guard:`
#[derive(Debug)]
pub struct MatchCase {
  /// What matching the pattern does, in order, the guard last. It matches if every step goes
  /// through; none, if it always does.
  pub steps: Vec<MatchStep>,
  pub body: Vec<Stmt>,
}

/// One step of matching a pattern.
#[derive(Debug)]
pub enum MatchStep {
  /// The pattern goes on only where this is true.
  Test(ExprId),
  /// Takes the subject apart, or binds a name of the pattern's.
  Do(Box<Stmt>),
  /// `a | b`: each alternative's steps, tried in order until one goes through.
  OneOf(Vec<Vec<MatchStep>>),
}

/// What a sequence or mapping pattern asks of its subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
  /// A sequence that is no `str`, `bytes` or `bytearray`, of `items` items, or that many `or_more`.
  Sequence { items: usize, or_more: bool },
  Mapping,
}

/// `except exception as name:`
#[derive(Debug)]
pub struct ExceptHandler {
  /// What it catches; everything, if not given.
  pub exception: Option<ExprId>,
  pub name: Option<String>,
  pub body: Vec<Stmt>,
}

/// `context as target` in a `with`.
#[derive(Debug)]
pub struct WithItem {
  pub context: ExprId,
  pub target: Option<AssignTarget>,
}

/// An import statement, as far as which modules it names: `import module`, or
/// `from module import names` with `level` leading dots.
#[derive(Debug)]
pub struct ModuleImport {
  pub level: u32,
  pub module: Option<String>,
  pub names: Vec<String>,
}

/// One imported name: a dotted module path in `import`, a single name in `from ... import`.
#[derive(Debug)]
pub struct ImportAlias {
  pub name: String,
  pub asname: Option<String>,
}

#[derive(Debug)]
pub enum AssignTarget {
  Name(String),
  /// `object.attr = ...`
  Attribute {
    object: ExprId,
    attr: String,
  },
  /// `object[index] = ...`
  Subscript {
    object: ExprId,
    index: ExprId,
  },
  /// `a, b = ...`, with plain names only. The one at `starred` takes what is left over (`a, *b`),
  /// as a list.
  Tuple {
    names: Vec<String>,
    starred: Option<usize>,
    span: TextRange,
  },
}

#[derive(Debug)]
pub struct FunctionDef {
  pub name: String,
  pub name_span: TextRange,
  /// Every named parameter: positional-only, then regular, then keyword-only.
  pub params: Vec<Param>,
  /// Has `*args`, which takes any extra positional arguments.
  pub has_varargs: bool,
  /// Has `**kwargs`, which takes any extra keyword arguments.
  pub has_kwargs: bool,
  /// The name of the `*args` parameter.
  pub vararg: Option<String>,
  /// The name of the `**kwargs` parameter.
  pub kwarg: Option<String>,
  /// A decorator may replace the function with anything.
  pub is_decorated: bool,
  /// The decorators, outermost first, each as the call `decorator(name)` on the defined name.
  pub decorators: Vec<ExprId>,
  /// Calling it gives a generator or coroutine rather than running the body: it contains
  /// `yield`, or is `async`.
  pub is_deferred: bool,
  /// It contains `yield` and is not `async`: calling it gives a generator, which runs the
  /// body as it is gone through.
  pub is_generator: bool,
  /// `async def` without `yield`: calling it gives a coroutine, and awaiting that runs the body.
  /// With `yield`, calling it gives an asynchronous generator (8.9.1), and it is neither this nor
  /// `is_generator`.
  pub is_coroutine: bool,
  /// Names the body (and functions nested in it) reads without binding them: what it can reach
  /// outside itself.
  pub free_names: Vec<String>,
  /// Of those, the ones a function around it binds, wherever in its body that is: each is that
  /// function's variable, never the module's nor a builtin of the name (4.2.2).
  pub enclosed: Vec<String>,
  /// Names the body, or a function or class nested in it, declares `global` or `nonlocal`,
  /// and so may rebind outside itself.
  pub rebinds: Vec<String>,
  /// The body, or a function, class or lambda nested in it, sets something on a module it
  /// reads out of `sys.modules` (see `binds::writes_through_sys_modules`).
  pub writes_through_sys_modules: bool,
  /// The names local to the function, by Python's rules: its parameters and every name its
  /// body binds, not counting the variables of comprehensions or what nested functions and
  /// classes bind, and not names declared `global` or `nonlocal`. Reading one before it is
  /// assigned raises `UnboundLocalError`; it is never looked up outside the function. Sorted.
  pub locals: Vec<String>,
  /// What is called inside the annotations of the parameters and the return value, which
  /// are evaluated where the function is defined.
  pub annotation_callees: Vec<ExprId>,
  /// What the function is declared to return.
  pub returns: Option<Annotation>,
  /// Earlier in the same block are `@overload`s of it: what it is declared to return is all that any
  /// of them gives.
  pub is_overloaded: bool,
  /// What the body does with attributes of its first parameter (`self`, for a method).
  pub on_first: Box<FirstParamUse>,
  /// The body sets attributes on one of its parameters, which it binds to nothing else, under
  /// names not written out (`setattr(target, name, value)`), or through its `__dict__`.
  pub fills_a_param: bool,
  /// The attribute names the body, or a function nested in it, assigns or deletes on something
  /// other than `self` (as [`Module::assigned_attributes_not_on_self`] counts them): what it
  /// may assign on a class or module once it runs.
  pub assigned_not_on_self: Vec<String>,
  /// The body has a `return` statement, not counting those of functions nested in it.
  pub has_return: bool,
  /// The body is `...` and nothing else (but a docstring): it says what the function is, not
  /// what it does, as in a stub, an overload or a protocol.
  pub is_declaration: bool,
  pub body: Vec<Stmt>,
}

#[derive(Debug)]
pub struct Param {
  pub name: String,
  pub span: TextRange,
  pub has_default: bool,
  /// The default value's expression, evaluated by the checker only when it is a literal.
  pub default: Option<ExprId>,
  pub kind: ParamKind,
  /// What the parameter is declared to be.
  pub annotation: Option<Annotation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
  PositionalOnly,
  /// Can be passed by position or by keyword.
  Regular,
  KeywordOnly,
}

#[derive(Debug)]
pub struct ClassDef {
  pub name: String,
  pub name_span: TextRange,
  /// The base classes, in order.
  pub bases: Vec<ExprId>,
  /// The class statement has something besides plain bases (a `metaclass=` keyword, `*bases`),
  /// so what the class inherits is not known.
  pub has_unknown_bases: bool,
  /// What is besides the bases is only a metaclass (`metaclass=M`, or `__metaclass__ = M` in
  /// the body): what the class inherits is listed.
  pub metaclass_only: bool,
  /// Every string literal its body writes, as a metaclass may use one to name what it puts in
  /// the classes it makes.
  pub strings: Vec<String>,
  /// The names the class body binds. Reading one there looks in the class body and then the
  /// module, not in a function around the class. Sorted.
  pub locals: Vec<String>,
  /// The names the class body binds only by assigning a plain value (see
  /// `binds::plain_values`): not descriptors it makes. Sorted.
  pub plain_values: Vec<String>,
  /// The names `__slots__` lists, when the class body assigns it a string or a tuple or list
  /// of strings; `None` if it has no `__slots__`, or one given otherwise (then `slots_unknown`).
  pub slots: Option<Vec<String>>,
  pub slots_unknown: bool,
  /// The values of the keywords in the class statement (`metaclass=pick()`), which are
  /// evaluated where the statement is.
  pub keywords: Vec<ExprId>,
  /// A decorator may replace the class with anything (or, like `dataclass`, add methods).
  pub is_decorated: bool,
  /// The decorators, outermost first, each as the call `decorator(name)` on the defined name.
  pub decorators: Vec<ExprId>,
  /// What `@dataclass` makes of it, if a decorator is written as `dataclass` and asks for
  /// nothing that is not modelled (`order=True`, `slots=True`).
  pub dataclass: Option<Dataclass>,
  pub body: Vec<Stmt>,
}

/// What `@dataclass`, if a decorator of a class is written as it, makes of the class. Whether
/// the decorator is `dataclasses.dataclass` is for the checker to find.
#[derive(Debug)]
pub struct Dataclass {
  /// The `__init__` it makes from the fields the class body declares, in order: each is a
  /// parameter (keyword-only after `KW_ONLY` or with `kw_only=True`), with its default, which
  /// the method keeps under the field's name; it then calls `__post_init__` if the class
  /// defines one. None with `init=False`, or for a class that defines its own.
  pub init: Option<Box<FunctionDef>>,
  /// The class attributes it replaces: each field declared with `field(...)` becomes its
  /// default, written again here, or is taken away when it has none.
  pub class_values: Vec<(String, Option<ExprId>)>,
  /// The `__match_args__` it gives the class: the fields its `__init__` takes by position. None
  /// where it was asked for none, or the class body sets its own.
  pub match_args: Option<Vec<String>>,
}

#[derive(Debug)]
pub enum Expr {
  Int(i64),
  Float(f64),
  Str(String),
  /// A `bytes` literal (`b"abc"`).
  Bytes,
  Bool(bool),
  None,
  Name(String),
  Attribute {
    object: ExprId,
    attr: String,
  },
  /// A call without `*args` / `**kwargs` unpacking, or with only a tuple, list or dict
  /// written out unpacked (`f(*(a, b), **{"k": v})`), which is the same as writing out its
  /// items. Other unpacking is [`Expr::ForwardingCall`] or [`Expr::UnpackingCall`].
  Call {
    callee: ExprId,
    args: Vec<ExprId>,
    keywords: Vec<(String, ExprId)>,
  },
  /// A call that hands on what the function it is written in was given beyond its named
  /// parameters, as it was given: `f(a, *args, **kwargs)`, where the function uses `args` and
  /// `kwargs` for nothing else. `call` is an [`Expr::Call`] of what is written out; the
  /// arguments handed on come after them (`star`: the extra positional ones, `double_star`:
  /// the extra keyword ones). `fallback` is the whole call as an [`Expr::UnpackingCall`], for
  /// when what the function was given is not known.
  ///
  /// `sequence` and `mapping`, also handed on: what is unpacked in `f(a, *items)` and
  /// `f(a, **options)`, each last of its kind, where everything else is a name or a constant,
  /// so that nothing runs between reading them and the call. Each is a name, or a name and an
  /// attribute (`self.path`). When `sequence` holds a tuple,
  /// its items are passed after the positional arguments. When `mapping` holds a dict whose
  /// keys are known, each is a keyword that may be passed.
  ForwardingCall {
    call: ExprId,
    star: bool,
    double_star: bool,
    sequence: Option<Vec<String>>,
    mapping: Option<Vec<String>>,
    fallback: ExprId,
  },
  /// A call with `*` or `**` unpacking of values known only when it runs: `f(*items)`, or
  /// `g(**options)` where `options` is used for more than handing on. `values` is everything
  /// written in the parentheses, in order, each unpacked value as a whole; `spread` is the
  /// same, laid out by how each is passed. Where what is unpacked turns out to be a tuple or
  /// list of known items, or a dict of known keys, the call is made with those; otherwise
  /// with arguments the checker does not know.
  UnpackingCall {
    callee: ExprId,
    values: Vec<ExprId>,
    spread: Spread,
    /// The call of an [`Expr::ForwardingCall`] when what it hands on is not known: made with
    /// arguments not known, `spread` only saying how it is written.
    forwarded: bool,
  },
  Binary {
    op: BinaryOp,
    lhs: ExprId,
    rhs: ExprId,
  },
  Unary {
    op: UnaryOp,
    operand: ExprId,
  },
  /// A single comparison; a chained one is an `and` of these (see `Module::expr`).
  Compare {
    op: CompareOp,
    lhs: ExprId,
    rhs: ExprId,
  },
  /// `element in container`, or `not in` when `negated`.
  Membership {
    negated: bool,
    element: ExprId,
    container: ExprId,
  },
  /// `lhs and rhs` / `lhs or rhs`; longer chains nest to the right.
  BoolOp {
    op: BoolOp,
    lhs: ExprId,
    rhs: ExprId,
  },
  /// `body if test else orelse`
  IfExp {
    test: ExprId,
    body: ExprId,
    orelse: ExprId,
  },
  /// Collection displays, without `*` / `**` unpacking.
  List(Vec<ExprId>),
  Tuple(Vec<ExprId>),
  Set(Vec<ExprId>),
  Dict(Vec<(ExprId, ExprId)>),
  /// A list, tuple or set display with `*` unpacking (`[first, *rest]`): each item, with
  /// whether it is unpacked.
  UnpackingDisplay {
    kind: DisplayKind,
    items: Vec<(ExprId, bool)>,
  },
  /// A dict display with `**` unpacking (`{**defaults, "k": v}`): each key and value, or
  /// what `**` unpacks.
  UnpackingDict(Vec<(Option<ExprId>, ExprId)>),
  /// `object[index]`.
  Subscript {
    object: ExprId,
    index: ExprId,
  },
  /// `object[start:stop:step]`, read; each bound may be left out.
  Slice {
    object: ExprId,
    start: Option<ExprId>,
    stop: Option<ExprId>,
    step: Option<ExprId>,
  },
  /// `start:stop:step` where it is not read straight from an object: in what is assigned to
  /// (`object[start:stop] = value`), or beside another index (`object[start:stop, i]`). The `slice`
  /// object it makes (6.3.3).
  SliceObject {
    start: Option<ExprId>,
    stop: Option<ExprId>,
    step: Option<ExprId>,
  },
  /// `yield value`, `yield from value` or `await value`. What it evaluates to is not modelled,
  /// but its operand is still evaluated.
  Suspend(SuspendKind, Option<ExprId>),
  /// `lambda params: body`: a function whose body returns one expression.
  Lambda(Box<FunctionDef>),
  /// `[element for target in iter if condition]` and its set, dict and generator forms.
  Comprehension(Box<Comprehension>),
  /// An f-string: its text and what is put in it, in order (implicitly joined strings among
  /// them).
  FString(Vec<FStringPiece>),
  /// `(target := value)`
  Named {
    target: String,
    value: ExprId,
  },
  /// Whether what `subject` is has this shape, as a pattern asks: a `bool`.
  HasShape {
    subject: ExprId,
    shape: Shape,
  },
  /// The name of the attribute a class pattern's positional pattern at `index`, of `given`, is
  /// matched with: `class.__match_args__[index]`.
  MatchArg {
    class: ExprId,
    index: usize,
    given: usize,
  },
  /// An operation that is not modelled, on operands that are: `a % b`, `x in items`,
  /// `items[1:]`, the expressions in an f-string. The operands are evaluated; what the
  /// operation does with them is not known. An f-string gives a `str` (`gives_str`).
  Opaque {
    parts: Vec<ExprId>,
    gives_str: bool,
  },
  /// An expression that is not modelled. It is still evaluated, so the checker must forget what
  /// it knew about the names it may bind.
  Unsupported {
    /// Names bound by `:=` inside the expression.
    binds: Vec<String>,
    /// As for [`Stmt::Unsupported`].
    reads: Vec<String>,
    calls: Vec<String>,
    operands: Vec<String>,
  },
}

/// Which of the expressions that hand control elsewhere an [`Expr::Suspend`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuspendKind {
  Yield,
  YieldFrom,
  Await,
}

/// The name a lambda's [`FunctionDef`] is given.
pub const LAMBDA: &str = "<lambda>";

#[derive(Debug)]
pub struct Comprehension {
  pub kind: ComprehensionKind,
  /// Its variables are not its own but the scope's around it, as in a Python 2 list
  /// comprehension: they keep the last element afterwards.
  pub leaks: bool,
  /// What each iteration produces: the element, or the key of a dict comprehension.
  pub element: ExprId,
  /// The value of a dict comprehension.
  pub value: Option<ExprId>,
  /// The `for` clauses, outermost first.
  pub clauses: Vec<ComprehensionClause>,
  /// For a generator expression a function binds to a local name it reads once, later in the
  /// same block and not in a loop of its own, with nothing else able to reach the name: where
  /// it is read. Only there can the generator be gone through (6.2.8).
  pub held_until: Option<TextRange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComprehensionKind {
  List,
  Set,
  Dict,
  /// A generator expression: produces its elements as it is iterated over.
  Generator,
}

#[derive(Debug)]
pub struct ComprehensionClause {
  /// A name or a flat tuple of names.
  pub target: AssignTarget,
  pub iter: ExprId,
  /// The `if` conditions that follow this `for`.
  pub conditions: Vec<ExprId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
  Not,
  Neg,
  /// `+x`.
  Pos,
  /// `~x`.
  Invert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareOp {
  Eq,
  NotEq,
  Lt,
  LtE,
  Gt,
  GtE,
  Is,
  IsNot,
}

/// A piece of an f-string.
#[derive(Debug, Clone, PartialEq)]
pub enum FStringPiece {
  /// Text written out.
  Text(String),
  /// `{value}` or `{value!s}`: what `str` of the value gives.
  Value(ExprId),
  /// `{value!r}`, `{value:>5}`, `{value!r:>5}`: the value shown by its `repr` (`'r'`) or its
  /// `str` (`'s'`, or no conversion), then formatted by a spec written out (empty for none).
  Spec {
    value: ExprId,
    conversion: Option<char>,
    spec: String,
  },
  /// Anything else put in it (`!a`, `{value=}`, a spec with fields in it): these expressions
  /// are evaluated, and what the piece is not known.
  Formatted(Vec<ExprId>),
}

/// What a `del` statement removes.
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteTarget {
  /// A variable, written as this [`Expr::Name`]: unbound.
  Name(ExprId),
  /// `del object.attr`
  Attribute(ExprId, String),
  /// `del object[index]`
  Item(ExprId, ExprId),
  /// `del object[start:stop:step]`, each bound may be left out.
  Slice {
    object: ExprId,
    start: Option<ExprId>,
    stop: Option<ExprId>,
    step: Option<ExprId>,
  },
}

/// What an [`Expr::UnpackingDisplay`] makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayKind {
  List,
  Tuple,
  Set,
}

/// The arguments of an [`Expr::UnpackingCall`], by how each is passed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spread {
  /// The positional arguments before the first `*`.
  pub args: Vec<ExprId>,
  /// The positional arguments from the first `*` on, each with whether it is unpacked.
  pub rest: Vec<(ExprId, bool)>,
  /// The keyword arguments written with a name.
  pub keywords: Vec<(String, ExprId)>,
  /// What each `**` unpacks, with how many of `keywords` are written before it.
  pub mappings: Vec<(usize, ExprId)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoolOp {
  And,
  Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
  Add,
  Sub,
  Mul,
  Div,
  /// `%`: the remainder of numbers, or a string formatted with values.
  Mod,
  /// `|`: the union of sets or dicts, or the bits of numbers. Only in an expression: `|=`
  /// changes a set or dict in place, which is not modelled.
  BitOr,
  /// `//`.
  FloorDiv,
  /// `**`.
  Pow,
  /// `&`: the common elements of sets, or the bits of numbers. Only in an expression, as `|`.
  BitAnd,
  /// `^`: the elements of sets in one only, or the bits of numbers. Only in an expression, as `|`.
  BitXor,
  /// `<<`.
  LShift,
  /// `>>`.
  RShift,
  /// `@`: no builtin type has it.
  MatMul,
}

impl BinaryOp {
  pub fn symbol(self) -> &'static str {
    match self {
      BinaryOp::Add => "+",
      BinaryOp::Sub => "-",
      BinaryOp::Mul => "*",
      BinaryOp::Div => "/",
      BinaryOp::Mod => "%",
      BinaryOp::BitOr => "|",
      BinaryOp::FloorDiv => "//",
      BinaryOp::Pow => "**",
      BinaryOp::BitAnd => "&",
      BinaryOp::BitXor => "^",
      BinaryOp::LShift => "<<",
      BinaryOp::RShift => ">>",
      BinaryOp::MatMul => "@",
    }
  }
}
