//! Which names a file reads that nothing binds where Python would look for them.
//!
//! Python decides at compile time which scope a name belongs to: a function's own, one of the
//! functions around it, the module's, or the builtins. A read that finds a binding in none of
//! them raises `NameError` when it runs. This pass works that out from the syntax alone, and
//! only claims a name is unbound when no binding of it exists anywhere it could come from: a
//! binding that comes later in the file, or on another path, counts.

use std::collections::HashSet;

use diagnostics::{Ranged, TextRange};
use ruff_python_ast::visitor::{self, Visitor};
use ruff_python_ast::{self as ast, ExprContext};

/// What the file says about the names it binds and reads.
#[derive(Debug, Default)]
pub struct NameFacts {
  /// Reads of names that are bound in no scope they could be looked up in, and are not
  /// builtins.
  pub unresolved: Vec<Unresolved>,
  /// Names the file is ready for not to be there: read inside a `try` or `with` that catches a
  /// `NameError` by name, or asked the builtins for (`hasattr(builtins, "name")`). Something
  /// outside the project may provide them.
  pub asked_names: Vec<String>,
  /// Whether it calls `exec`.
  pub executes: bool,
  /// Every name bound at module level, by any statement, or by `global` in a function.
  pub module_names: Vec<String>,
  /// `from <dots><module> import *`.
  pub star_imports: Vec<(u32, Option<String>)>,
  /// `from <dots><module> import name`, outside a `try` that catches a failed import: each
  /// imported name with where it is written.
  pub from_imports: Vec<FromImport>,
  /// The file can bind module-level names in ways that are not written as bindings: `exec`
  /// or `eval` without a namespace of its own (not on a path only Python 2 takes, when the
  /// code is Python 3), `globals()`, `locals()` at module level, `__builtins__`,
  /// `sys.modules[__name__]`; or it does not parse, and what it binds is not all known (set
  /// when it is lowered).
  pub dynamic: bool,
  /// The file binds its own module-level names in ways that are not written as bindings:
  /// what `dynamic` says.
  pub binds_unseen: bool,
  /// The file may set attributes on modules by name: it calls `setattr` or `delattr` with a
  /// name that is not written out, or reaches into `sys.modules`.
  pub sets_module_attributes: bool,
  /// It does so on what an attribute holds (`setattr(self.model, name, value)`), which is a module only
  /// where some file of the project uses one as a value (see [`crate::Module::modules_as_values`]). Not
  /// counted in `sets_module_attributes`.
  pub sets_attributes_on_held: bool,
  /// Names the file adds to the builtins: `builtins.name = ...`.
  pub builtins_added: Vec<String>,
  /// The file adds names to the builtins in a way that does not say which.
  pub builtins_added_unseen: bool,
  /// Its functions that add to the builtins what a call of them names: which is known where every call
  /// is.
  pub builtins_adders: Vec<BuiltinsAdder>,
  /// What it imports under another name, by the name it has there (`from a import b as c`: `b`).
  pub imported_renamed: Vec<String>,
  /// The file may bind names that nothing in it shows, as `dynamic` says, other than where it only reads
  /// them (`globals()[name]`, `name in globals()`): then what nothing binds is still not there.
  pub names_unseen: bool,
  /// Names given to `setattr` with a name that is not written out, as the object: what may
  /// get attributes nobody can list.
  pub dynamic_setattr_targets: Vec<String>,
  /// The modules given attributes by a name not written out through a module-level name that
  /// only `import` binds (`import sys` and `setattr(sys, self.name, value)`): only that module,
  /// which may not be one of the project's, gets them. Not counted in `sets_module_attributes`.
  pub sets_attributes_on_imported: Vec<String>,
  /// The file reaches into `sys.modules`, through which any module may be changed. Not by
  /// itself `dynamic`: a module rarely gives itself names that way, so what it reads that
  /// nothing binds is reported as a warning.
  pub reaches_sys_modules: bool,
  /// The file calls `setattr` or `delattr` with a name that is not written out, on anything.
  pub sets_attributes_by_name: bool,
  /// The code the file runs as it is imported, not counting the bodies of its functions,
  /// sets something on a module it reads out of `sys.modules` (see
  /// `binds::writes_through_sys_modules`).
  pub writes_through_sys_modules: bool,
  /// The file reaches `sys.meta_path` or `sys.path_hooks`: it may install an import hook,
  /// which can make up submodules of any package (`flask.ext.foo` for `flask_foo`).
  pub reaches_import_hooks: bool,
  /// The names the file looks up in `sys.modules` written out (`sys.modules["app"]`): where
  /// one is the file's own, it is as `sys.modules[__name__]` (see `binds_unseen`). A lookup so,
  /// read (`sys.modules["unittest"]`, `sys.modules.get("unittest")`), or a test of whether a
  /// name is there, is not counted in `reaches_sys_modules`: the module cache holds each module
  /// under the name it was imported by (5.3.1), so only the module of that name is reached,
  /// which the checker counts where it is one of the project's.
  pub sys_modules_keys: Vec<String>,
  /// Those it puts something under, or takes the module from (`del sys.modules["app"]`): what is
  /// imported under the name may be something else than the module of that name (5.3.1).
  pub sys_modules_replaced: Vec<String>,
  /// What `writes_through_sys_modules` would be, were the file to reach into `sys.modules`: for
  /// a file whose lookups written out name a module of the project.
  pub writes_through_sys_modules_if_reached: bool,
  /// The same, counting the bodies of its functions and lambdas: whether anything in the file
  /// sets something on a module it reads out of `sys.modules`. Only then does reaching into it
  /// count in `sets_module_attributes`.
  pub writes_through_sys_modules_anywhere: bool,
  /// What `__all__` is set to, when it is a list or tuple of strings written out; `None` if
  /// it is not set, or not like that (see `all_unknown`).
  pub all_names: Option<Vec<String>>,
  pub all_unknown: bool,
  /// Code that runs only on Python 2: a branch whose test is certainly false on Python 3
  /// (`if six.PY2:`, the `else` of `if PY3:`), and what follows such a test in an `and`.
  pub py2_only: Vec<TextRange>,
  /// The tests of `if` and `elif` that are certainly true, or false, on Python 3: where they
  /// are written.
  pub true_on_py3: Vec<TextRange>,
  pub false_on_py3: Vec<TextRange>,
  /// Attribute names asked about with `hasattr(object, "name")`, anywhere in the file.
  pub probed_attributes: Vec<String>,
  /// Of those, the ones asked of `self`, or of `cls`.
  pub probed_on_self: Vec<String>,
  /// Whether anything in the file is annotated: a parameter, a return value or a variable.
  pub annotates: bool,
  /// Whether anything is with more than plain builtin types (`int`, `str | None`), whose values
  /// give nothing but builtin values.
  pub annotates_objects: bool,
  /// The modules imports name, outside a `try` that catches a failed import, with where each
  /// is written: `import a.b` names `a.b`, and `from a import b` names `a` and, in case it
  /// is a submodule, `a.b`. Relative imports are left out.
  pub imported_modules: Vec<ImportedModule>,
  /// The bodies of `if` statements, and of their `elif` and `else` clauses, where a test of
  /// the statement asks which version of Python is running.
  pub version_tested: Vec<TextRange>,
  /// Private names (one leading underscore, not a dunder) the file may read as attributes:
  /// attributes read or deleted, names read, and words in strings (`getattr(o, "_x")`,
  /// `__slots__`).
  pub private_reads: HashSet<String>,
  /// Private attributes set through `self` (`self._x = ...`), with where the name is written.
  pub private_self_stores: Vec<(String, TextRange)>,
}

/// Whether `name` has one leading underscore and is not a dunder: an attribute meant for the
/// project's own code.
pub fn is_private(name: &str) -> bool {
  name.starts_with('_') && !name.starts_with("__") && name.len() > 1
}

/// A module an import names. See [`NameFacts::imported_modules`].
#[derive(Debug)]
pub struct ImportedModule {
  pub name: String,
  pub range: TextRange,
  /// From `from a import b`: `a.b`, which is a module only if `b` is not a name `a` defines.
  pub maybe_attribute: bool,
}

#[derive(Debug)]
pub struct Unresolved {
  pub name: String,
  pub range: TextRange,
  /// The tests that decide whether it is reached (of an `if`, or the left of an `and` or `or`), and what each
  /// comes out as where it is.
  pub under: Vec<(TextRange, bool)>,
}

/// A function that adds to the builtins under names it is given (see [`NameFacts::builtins_adders`]).
#[derive(Debug)]
pub struct BuiltinsAdder {
  pub function: String,
  pub named_by: NamedBy,
}

/// What of a call says a name.
#[derive(Debug)]
pub enum NamedBy {
  /// The keywords it is called with, other than its parameters', given here:
  /// `def add(**names): for name, value in names.items(): setattr(builtins, name, value)`.
  Keywords(Vec<String>),
  /// A parameter, by its place among those a call may give by position, and its name.
  Parameter(usize, String),
}

#[derive(Debug)]
pub struct FromImport {
  pub level: u32,
  pub module: Option<String>,
  pub name: String,
  pub range: TextRange,
}

/// The builtins of Python 3, and those of Python 2 that code written for both still names
/// on paths only Python 2 takes.
const BUILTINS: &[&str] = &[
  "ArithmeticError",
  "AssertionError",
  "AttributeError",
  "BaseException",
  "BaseExceptionGroup",
  "BlockingIOError",
  "BrokenPipeError",
  "BufferError",
  "BytesWarning",
  "ChildProcessError",
  "ConnectionAbortedError",
  "ConnectionError",
  "ConnectionRefusedError",
  "ConnectionResetError",
  "DeprecationWarning",
  "EOFError",
  "Ellipsis",
  "EncodingWarning",
  "EnvironmentError",
  "Exception",
  "ExceptionGroup",
  "False",
  "FileExistsError",
  "FileNotFoundError",
  "FloatingPointError",
  "FutureWarning",
  "GeneratorExit",
  "IOError",
  "ImportError",
  "ImportWarning",
  "IndentationError",
  "IndexError",
  "InterruptedError",
  "IsADirectoryError",
  "KeyError",
  "KeyboardInterrupt",
  "LookupError",
  "MemoryError",
  "ModuleNotFoundError",
  "NameError",
  "None",
  "NotADirectoryError",
  "NotImplemented",
  "NotImplementedError",
  "OSError",
  "OverflowError",
  "PendingDeprecationWarning",
  "PermissionError",
  "ProcessLookupError",
  "PythonFinalizationError",
  "RecursionError",
  "ReferenceError",
  "ResourceWarning",
  "RuntimeError",
  "RuntimeWarning",
  "StopAsyncIteration",
  "StopIteration",
  "SyntaxError",
  "SyntaxWarning",
  "SystemError",
  "SystemExit",
  "TabError",
  "TimeoutError",
  "True",
  "TypeError",
  "UnboundLocalError",
  "UnicodeDecodeError",
  "UnicodeEncodeError",
  "UnicodeError",
  "UnicodeTranslateError",
  "UnicodeWarning",
  "UserWarning",
  "ValueError",
  "Warning",
  "WindowsError",
  "ZeroDivisionError",
  "__build_class__",
  "__debug__",
  "__import__",
  "abs",
  "aiter",
  "all",
  "anext",
  "any",
  "ascii",
  "bin",
  "bool",
  "breakpoint",
  "bytearray",
  "bytes",
  "callable",
  "chr",
  "classmethod",
  "compile",
  "complex",
  "copyright",
  "credits",
  "delattr",
  "dict",
  "dir",
  "divmod",
  "enumerate",
  "eval",
  "exec",
  "exit",
  "filter",
  "float",
  "format",
  "frozendict",
  "frozenset",
  "getattr",
  "globals",
  "hasattr",
  "hash",
  "help",
  "hex",
  "id",
  "input",
  "int",
  "isinstance",
  "issubclass",
  "iter",
  "len",
  "license",
  "list",
  "locals",
  "map",
  "max",
  "memoryview",
  "min",
  "next",
  "object",
  "oct",
  "open",
  "ord",
  "pow",
  "print",
  "property",
  "quit",
  "range",
  "repr",
  "reversed",
  "round",
  "set",
  "setattr",
  "slice",
  "sorted",
  "staticmethod",
  "str",
  "sum",
  "super",
  "tuple",
  "type",
  "vars",
  "zip",
  // Python 2.
  "StandardError",
  "apply",
  "basestring",
  "buffer",
  "cmp",
  "coerce",
  "execfile",
  "file",
  "intern",
  "long",
  "raw_input",
  "reduce",
  "reload",
  "unichr",
  "unicode",
  "xrange",
  // Not builtins, but always there to be read: what the checker's own fixtures and other type
  // checkers use to show a type, and `_`, which `gettext.install` adds to the builtins.
  "reveal_type",
  "_",
];

/// What `gettext`'s `install` may add to the builtins.
const GETTEXT_NAMES: &[&str] = &["_", "gettext", "ngettext", "pgettext", "npgettext"];

/// Names every module has, and those a class body or method has besides.
const IMPLICIT: &[&str] = &[
  "__name__",
  "__file__",
  "__doc__",
  "__builtins__",
  "__spec__",
  "__loader__",
  "__package__",
  "__path__",
  "__cached__",
  "__annotations__",
  "__dict__",
  "__module__",
  "__qualname__",
  "__class__",
];

/// Whether `name` is there to be read without the file binding it.
pub fn is_builtin(name: &str) -> bool {
  BUILTINS.contains(&name) || IMPLICIT.contains(&name)
}

/// The names of the builtins.
pub fn builtin_names() -> impl Iterator<Item = &'static str> {
  BUILTINS.iter().copied()
}

/// The exceptions that catch a `NameError`, or a failed import.
const CATCH_NAME_ERROR: &[&str] = &["NameError", "Exception", "BaseException"];
const CATCH_IMPORT_ERROR: &[&str] = &[
  "ImportError",
  "ModuleNotFoundError",
  "Exception",
  "BaseException",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
  Module,
  Function,
  Class,
  /// A lambda or a comprehension: a function scope, which in a class body this pass lets see
  /// the class's names (Python does not, except for a comprehension's first iterable).
  Inline,
}

#[derive(Debug)]
struct Scope {
  kind: Kind,
  parent: Option<usize>,
  bound: HashSet<String>,
  globals: HashSet<String>,
  /// Its names may be written through `locals()` or `vars()`.
  dynamic: bool,
}

struct Read {
  scope: usize,
  name: String,
  range: TextRange,
  /// Its innermost place in [`Walker::branches`].
  under: Option<usize>,
}

/// The names shown to be there at a point of the code, by a read that has succeeded or a question
/// that was answered yes. `None` where the code has left (a `return`, a `raise`).
type Shown = Option<HashSet<String>>;

/// What is shown where two paths meet: what both show, of those that get there.
fn on_both(a: Shown, b: Shown) -> Shown {
  match (a, b) {
    (Some(a), Some(b)) => Some(a.into_iter().filter(|name| b.contains(name)).collect()),
    (a, b) => a.or(b),
  }
}

/// Whether evaluating `expr`, a call written as a statement, ends the program: `sys.exit()`.
fn ends_the_program(expr: &ast::Expr) -> bool {
  let ast::Expr::Call(call) = expr else {
    return false;
  };
  match &*call.func {
    ast::Expr::Name(name) => matches!(name.id.as_str(), "exit" | "quit"),
    ast::Expr::Attribute(attribute) => {
      let of = |module: &str| matches!(&*attribute.value, ast::Expr::Name(name) if name.id.as_str() == module);
      (of("sys") && attribute.attr.as_str() == "exit") || (of("os") && attribute.attr.as_str() == "_exit")
    }
    _ => false,
  }
}

/// Whether `expr` is `sys.modules`.
fn is_sys_modules(expr: &ast::Expr) -> bool {
  matches!(expr, ast::Expr::Attribute(attribute)
    if attribute.attr.as_str() == "modules"
      && matches!(&*attribute.value, ast::Expr::Name(object) if object.id.as_str() == "sys"))
}

/// The name `expr` asks the builtins for: `hasattr(builtins, "name")`.
fn asked_of_builtins(expr: &ast::Expr) -> Option<&str> {
  let ast::Expr::Call(call) = expr else {
    return None;
  };
  match (&*call.func, &*call.arguments.args) {
    (ast::Expr::Name(callee), [ast::Expr::Name(object), ast::Expr::StringLiteral(name)])
      if callee.id.as_str() == "hasattr" && matches!(object.id.as_str(), "builtins" | "__builtin__") =>
    {
      Some(name.value.to_str())
    }
    _ => None,
  }
}

/// Whether `test` asks what the module is run as: `__name__ == "__main__"` is false where it is imported and
/// true where it is the program (Library Reference, `__main__`), whichever the checker goes through.
fn asks_how_it_is_run(test: &ast::Expr) -> bool {
  match test {
    ast::Expr::Name(name) => name.id.as_str() == "__name__",
    ast::Expr::Compare(compare) => compare.operands.iter().any(asks_how_it_is_run),
    ast::Expr::BoolOp(boolop) => boolop.values.iter().any(asks_how_it_is_run),
    ast::Expr::UnaryOp(unary) => asks_how_it_is_run(&unary.operand),
    _ => false,
  }
}

/// Whether `expr` is `builtins.__dict__`.
fn is_builtins_dict(expr: &ast::Expr) -> bool {
  matches!(expr, ast::Expr::Attribute(attribute)
    if attribute.attr.as_str() == "__dict__"
      && matches!(&*attribute.value, ast::Expr::Name(name)
        if matches!(name.id.as_str(), "builtins" | "__builtin__")))
}

/// The namespace `expr` only reads, `globals()` or the builtins' (`builtins.__dict__`, `__builtins__`), and
/// the name it is asked for where that is written out: `g[name]`, `name in g`, `g.get(name)`, `g.keys()`,
/// `list(g)`. Nothing it gives can change what names there are.
fn namespace_only_read(expr: &ast::Expr) -> Option<(&ast::Expr, Option<&str>)> {
  let (read, asked) = match expr {
    ast::Expr::Subscript(subscript) if subscript.ctx == ExprContext::Load => {
      (&*subscript.value, Some(&*subscript.slice))
    }
    ast::Expr::Compare(compare) if matches!(&*compare.ops, [ast::CmpOp::In | ast::CmpOp::NotIn]) => {
      (&compare.operands[1], Some(&compare.operands[0]))
    }
    ast::Expr::Call(call) => match (&*call.func, &*call.arguments.args) {
      (ast::Expr::Attribute(method), args) => match method.attr.as_str() {
        "get" => (&*method.value, args.first()),
        "keys" | "values" | "items" | "copy" => (&*method.value, None),
        _ => return None,
      },
      (ast::Expr::Name(name), [namespace])
        if matches!(name.id.as_str(), "list" | "sorted" | "len" | "set" | "tuple" | "dict" | "frozenset") =>
      {
        (namespace, None)
      }
      _ => return None,
    },
    _ => return None,
  };
  let is_namespace = match read {
    ast::Expr::Call(call) => {
      call.arguments.is_empty() && matches!(&*call.func, ast::Expr::Name(name) if name.id.as_str() == "globals")
    }
    ast::Expr::Attribute(_) => is_builtins_dict(read),
    ast::Expr::Name(name) => name.id.as_str() == "__builtins__",
    _ => false,
  };
  let asked = match asked {
    Some(ast::Expr::StringLiteral(name)) => Some(name.value.to_str()),
    _ => None,
  };
  is_namespace.then_some((read, asked))
}

/// What of a call of `def` says what its variable `name` holds, where nothing else does: a parameter never
/// given another value, or the target of loops over its `**` parameter, which it uses for nothing else.
fn named_by(def: &ast::StmtFunctionDef, name: &str) -> Option<NamedBy> {
  /// How often a name is read, set, and set by a loop over the items or keys of another.
  struct Uses<'n> {
    name: &'n str,
    given: Option<&'n str>,
    sets: usize,
    loops: usize,
    given_uses: usize,
  }
  impl<'a> Visitor<'a> for Uses<'_> {
    fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
      if let ast::Stmt::For(looping) = stmt {
        let is_given = |expr: &ast::Expr| {
          matches!(expr, ast::Expr::Name(name) if Some(name.id.as_str()) == self.given)
        };
        let is_name = |expr: &ast::Expr| matches!(expr, ast::Expr::Name(name) if name.id.as_str() == self.name);
        let over = |of: &str| {
          matches!(&*looping.iter, ast::Expr::Call(call)
            if call.arguments.is_empty()
              && matches!(&*call.func, ast::Expr::Attribute(method)
                if method.attr.as_str() == of && is_given(&method.value)))
        };
        let by_loop = match &*looping.target {
          ast::Expr::Tuple(pair) => matches!(&*pair.elts, [first, second] if is_name(first) && !is_name(second)) && over("items"),
          target => is_name(target) && (is_given(&looping.iter) || over("keys")),
        };
        self.loops += usize::from(by_loop);
      }
      visitor::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      if let ast::Expr::Name(name) = expr {
        self.sets += usize::from(name.id.as_str() == self.name && name.ctx != ExprContext::Load);
        self.given_uses += usize::from(Some(name.id.as_str()) == self.given);
      }
      visitor::walk_expr(self, expr);
    }
  }
  let given = def.parameters.kwarg.as_ref().map(|given| given.name.as_str());
  let mut uses = Uses { name, given, sets: 0, loops: 0, given_uses: 0 };
  uses.visit_body(&def.body);
  let parameters = def.parameters.posonlyargs.iter().chain(&def.parameters.args);
  let own = |parameter: &ast::ParameterWithDefault| parameter.parameter.name.as_str().to_string();
  if uses.sets == 0 {
    return parameters
      .map(own)
      .position(|parameter| parameter == name)
      .map(|at| NamedBy::Parameter(at, name.to_string()));
  }
  (uses.sets == uses.loops && uses.given_uses == uses.loops)
    .then(|| NamedBy::Keywords(parameters.chain(&def.parameters.kwonlyargs).map(own).collect()))
}

struct Walker {
  /// What the file has said about the version of Python so far.
  versions: Versions,
  scopes: Vec<Scope>,
  current: usize,
  reads: Vec<Read>,
  /// The branches gone into: each with the one it is in, its test, and what that comes out as.
  branches: Vec<(Option<usize>, TextRange, bool)>,
  /// The innermost of them at the point reached.
  under: Option<usize>,
  /// Inside a `try` body whose handlers catch a `NameError`.
  name_guarded: u32,
  /// Of those, the ones that name `NameError`: the code is ready for a name not to be there,
  /// where `except Exception` is ready for anything.
  name_asked: u32,
  /// What is shown to be there at the point reached (see [`Shown`]).
  shown: Shown,
  /// Inside a `try` body whose handlers catch a failed import.
  import_guarded: u32,
  /// Inside the module's own `__getattr__`, which the checker follows for each name it is
  /// asked for: what it does with `globals()` is seen there.
  in_module_getattr: bool,
  /// Annotations are evaluated where they are written: there is no
  /// `from __future__ import annotations`.
  annotations_evaluated: bool,
  /// Python 2, where a list comprehension's variables are those of the scope it is in.
  python2: bool,
  /// `setattr` and `delattr` calls with a name not written out whose object is a bare name:
  /// the scope each is in, and the name. Whether the name is the module's or a function's own
  /// is known once the whole file is walked (4.2.2: a name bound anywhere in a function body is
  /// local throughout it).
  set_by_name_on: Vec<(usize, String)>,
  /// Module-level names bound by `import`, with the module each binds, while walking one.
  importing: Option<String>,
  /// The names `import builtins as name` binds.
  builtins_as: Vec<String>,
  /// Where `globals()` and the namespace of the builtins are only read (see [`namespace_only_read`]).
  only_read: HashSet<TextRange>,
  /// The variables `setattr(builtins, name, ...)` takes its name from, each with the scope it is in; one
  /// in an expression of any other kind has none.
  added_under: Vec<Option<(usize, String)>>,
  /// Module-level names `import` binds, and the modules; and those bound any other way too.
  import_bound: std::collections::HashMap<String, Vec<String>>,
  bound_otherwise: HashSet<String>,
  facts: NameFacts,
}

/// Works out what `body`, a module, binds and reads.
pub(crate) fn name_facts(body: &[ast::Stmt], python2: bool) -> NameFacts {
  let mut walker = Walker {
    python2,
    set_by_name_on: Vec::new(),
    importing: None,
    builtins_as: Vec::new(),
    only_read: HashSet::new(),
    added_under: Vec::new(),
    import_bound: std::collections::HashMap::new(),
    bound_otherwise: HashSet::new(),
    versions: Versions::default(),
    scopes: vec![Scope {
      kind: Kind::Module,
      parent: None,
      bound: HashSet::new(),
      globals: HashSet::new(),
      dynamic: false,
    }],
    current: 0,
    reads: Vec::new(),
    branches: Vec::new(),
    under: None,
    name_guarded: 0,
    name_asked: 0,
    shown: Some(HashSet::new()),
    import_guarded: 0,
    in_module_getattr: false,
    annotations_evaluated: !body.iter().any(|stmt| {
      matches!(stmt, ast::Stmt::ImportFrom(import)
        if import.module.as_ref().is_some_and(|module| module.as_str() == "__future__")
          && import.names.iter().any(|alias| alias.name.as_str() == "annotations"))
    }),
    facts: NameFacts::default(),
  };
  walker.visit_body(body);
  let mut facts = std::mem::take(&mut walker.facts);
  facts.writes_through_sys_modules_if_reached = crate::binds::writes_through_sys_modules(body, false);
  facts.writes_through_sys_modules =
    facts.reaches_sys_modules && facts.writes_through_sys_modules_if_reached;
  facts.writes_through_sys_modules_anywhere = crate::binds::writes_through_sys_modules(body, true);
  // Reading modules out of `sys.modules`, handing them on, or putting entries back, gives no
  // module names: only setting something on what is read does.
  if facts.reaches_sys_modules && facts.writes_through_sys_modules_anywhere {
    facts.sets_module_attributes = true;
  }
  let mut module_names: Vec<String> = walker.scopes[0].bound.iter().cloned().collect();
  module_names.sort();
  facts.module_names = module_names;
  // A function's own parameter or local holds a module only where one was handed to it: in
  // code followed, the checker sees the module given names there (`TyCheck::setattr_by_name`),
  // and a module handed to code not followed keeps its names. What a module-level name, or
  // any other object, holds may be a module.
  // One `import` binds and nothing else holds only the module it imports.
  let mut imported = Vec::new();
  for (scope, name) in &walker.set_by_name_on {
    if walker.function_local(*scope, name) {
      continue;
    }
    match walker.import_bound.get(name) {
      Some(modules) if !walker.bound_otherwise.contains(name) => imported.extend(modules.iter().cloned()),
      _ => {
        facts.sets_module_attributes = true;
        facts.sets_attributes_by_name = true;
      }
    }
  }
  imported.sort();
  imported.dedup();
  facts.sets_attributes_on_imported = imported;
  // One left was not in a function that says where its names are from.
  facts.builtins_added_unseen |= !walker.added_under.is_empty();
  if !facts.names_unseen {
    for read in &walker.reads {
      if !walker.resolves(read.scope, &read.name) && !is_builtin(&read.name) {
        facts.unresolved.push(Unresolved { name: read.name.clone(), range: read.range, under: walker.enclosing(read.under) });
      }
    }
  }
  facts
}

impl Walker {
  /// Goes into a branch that runs where `test` comes out as `outcome` (see [`Unresolved::under`]).
  fn enter_under(&mut self, test: &ast::Expr, outcome: bool) {
    if !asks_how_it_is_run(test) {
      self.branches.push((self.under, test.range(), outcome));
      self.under = Some(self.branches.len() - 1);
    }
  }

  /// The tests of branch `at` and of those it is in.
  fn enclosing(&self, at: Option<usize>) -> Vec<(TextRange, bool)> {
    std::iter::successors(at, |at| self.branches[*at].0)
      .map(|at| (self.branches[at].1, self.branches[at].2))
      .collect()
  }

  fn show(&mut self, name: &str) {
    if let Some(shown) = &mut self.shown {
      shown.insert(name.to_string());
    }
  }

  /// Adds what `test` shows where it came out as `outcome`.
  fn show_by(&mut self, test: &ast::Expr, outcome: bool) {
    match test {
      ast::Expr::UnaryOp(unary) if unary.op == ast::UnaryOp::Not => self.show_by(&unary.operand, !outcome),
      // Every part of an `and` that is true is, and of an `or` that is false is not.
      ast::Expr::BoolOp(boolop) if (boolop.op == ast::BoolOp::And) == outcome => {
        for value in &boolop.values {
          self.show_by(value, outcome);
        }
      }
      _ if outcome => {
        if let Some(name) = asked_of_builtins(test) {
          self.show(name);
        }
      }
      _ => {}
    }
  }

  /// Walks something that may not run, or may stop part way: what it shows is not shown after.
  fn maybe(&mut self, walk: impl FnOnce(&mut Self)) {
    let before = self.shown.clone();
    walk(self);
    self.shown = before;
  }

  fn push(&mut self, kind: Kind) -> usize {
    let parent = self.current;
    self.scopes.push(Scope {
      kind,
      parent: Some(parent),
      bound: HashSet::new(),
      globals: HashSet::new(),
      dynamic: false,
    });
    self.current = self.scopes.len() - 1;
    parent
  }

  fn bind(&mut self, name: &str) {
    let scope = if self.scopes[self.current].globals.contains(name) {
      0
    } else {
      self.current
    };
    if scope == 0 {
      match (&self.importing, self.current) {
        (Some(module), 0) => {
          self
            .import_bound
            .entry(name.to_string())
            .or_default()
            .push(module.clone());
        }
        _ => {
          self.bound_otherwise.insert(name.to_string());
        }
      }
    }
    self.scopes[scope].bound.insert(name.to_string());
  }

  /// Binds where `:=` binds: in the nearest scope that is not a comprehension's.
  fn bind_walrus(&mut self, name: &str) {
    let mut scope = self.current;
    while self.scopes[scope].kind == Kind::Inline
      && let Some(parent) = self.scopes[scope].parent
    {
      scope = parent;
    }
    let saved = std::mem::replace(&mut self.current, scope);
    self.bind(name);
    self.current = saved;
  }

  fn bind_parameters(&mut self, parameters: &ast::Parameters) {
    for parameter in parameters.iter() {
      self.bind(parameter.name().as_str());
    }
  }

  fn visit_defaults(&mut self, parameters: &ast::Parameters) {
    for default in parameters
      .iter_non_variadic_params()
      .filter_map(|param| param.default.as_deref())
    {
      self.visit_expr(default);
    }
  }

  fn bind_type_params(&mut self, type_params: Option<&ast::TypeParams>) {
    for type_param in type_params.into_iter().flat_map(|params| params.iter()) {
      let name = match type_param {
        ast::TypeParam::TypeVar(param) => &param.name,
        ast::TypeParam::ParamSpec(param) => &param.name,
        ast::TypeParam::TypeVarTuple(param) => &param.name,
      };
      self.bind(name.as_str());
    }
  }

  /// Whether a read of `name` in scope `from` finds a binding of it.
  /// Whether `name`, read in scope `from`, is a parameter or local of a function (or lambda,
  /// or comprehension) it is in, not a name of the module or a class.
  fn function_local(&self, from: usize, name: &str) -> bool {
    if self.scopes[from].globals.contains(name) {
      return false;
    }
    let mut scope = Some(from);
    while let Some(index) = scope {
      let info = &self.scopes[index];
      match info.kind {
        Kind::Module => return false,
        Kind::Class if index == from => return false,
        Kind::Class => {}
        Kind::Function | Kind::Inline => {
          if info.bound.contains(name) {
            return true;
          }
          if info.globals.contains(name) {
            return false;
          }
        }
      }
      scope = info.parent;
    }
    false
  }

  fn resolves(&self, from: usize, name: &str) -> bool {
    if self.scopes[from].globals.contains(name) {
      return self.scopes[0].bound.contains(name) || self.scopes[0].dynamic;
    }
    let inline_in = |scope: usize| {
      self.scopes[from].kind == Kind::Inline && self.scopes[from].parent == Some(scope)
    };
    let mut scope = Some(from);
    while let Some(index) = scope {
      let info = &self.scopes[index];
      // A class's names are seen in its own body only.
      let visible = index == from || info.kind != Kind::Class || inline_in(index);
      if visible && (info.bound.contains(name) || info.dynamic) {
        return true;
      }
      scope = info.parent;
    }
    false
  }

  fn visit_comprehension_scope(
    &mut self,
    generators: &[ast::Comprehension],
    produced: &[&ast::Expr],
  ) {
    // The first iterable is evaluated outside.
    if let Some(first) = generators.first() {
      self.visit_expr(&first.iter);
    }
    let parent = self.push(Kind::Inline);
    self.maybe(|this| {
      for (index, generator) in generators.iter().enumerate() {
        if index > 0 {
          this.visit_expr(&generator.iter);
        }
        this.visit_expr(&generator.target);
        for condition in &generator.ifs {
          this.visit_expr(condition);
          this.show_by(condition, true);
        }
      }
      for expr in produced {
        this.visit_expr(expr);
      }
    });
    self.current = parent;
  }
}

/// Whether one of `handlers` catches an exception named in `caught`.
fn catches(handlers: &[ast::ExceptHandler], caught: &[&str]) -> bool {
  let bare = |handler: &ast::ExceptHandler| {
    let ast::ExceptHandler::ExceptHandler(handler) = handler;
    handler.type_.is_none()
  };
  handlers.iter().any(bare) || catches_by_name(handlers, caught)
}

/// [`catches`], not counting a bare `except:`.
fn catches_by_name(handlers: &[ast::ExceptHandler], caught: &[&str]) -> bool {
  fn names(expr: &ast::Expr, caught: &[&str]) -> bool {
    match expr {
      ast::Expr::Name(name) => caught.contains(&name.id.as_str()),
      ast::Expr::Tuple(tuple) => tuple.elts.iter().any(|item| names(item, caught)),
      _ => false,
    }
  }
  handlers.iter().any(|handler| {
    let ast::ExceptHandler::ExceptHandler(handler) = handler;
    handler
      .type_
      .as_deref()
      .is_some_and(|exception| names(exception, caught))
  })
}

impl Walker {
  /// Notes what `expr` reads or sets of the private attributes (see
  /// [`NameFacts::private_reads`]).
  fn note_private(&mut self, expr: &ast::Expr) {
    let reads = &mut self.facts.private_reads;
    match expr {
      ast::Expr::Attribute(attribute) => {
        let attr = attribute.attr.as_str();
        if !is_private(attr) {
          return;
        }
        if attribute.ctx != ExprContext::Store {
          reads.insert(attr.to_string());
        } else if matches!(&*attribute.value, ast::Expr::Name(object) if object.id.as_str() == "self")
        {
          self
            .facts
            .private_self_stores
            .push((attr.to_string(), attribute.attr.range()));
        }
      }
      ast::Expr::Name(name) if name.ctx != ExprContext::Store && is_private(name.id.as_str()) => {
        reads.insert(name.id.to_string());
      }
      ast::Expr::StringLiteral(string) => {
        let text = string.value.to_str();
        let words = text.split(|c: char| !(c.is_alphanumeric() || c == '_'));
        reads.extend(words.filter(|word| is_private(word)).map(str::to_string));
      }
      _ => {}
    }
  }
}

/// Whether an annotation names nothing but numbers, strings and `None`: what their methods and
/// attributes give is builtin too, however far one goes.
fn is_plain(annotation: &ast::Expr) -> bool {
  match annotation {
    ast::Expr::Name(name) => matches!(name.id.as_str(), "int" | "float" | "bool" | "complex" | "str" | "bytes"),
    ast::Expr::NoneLiteral(_) => true,
    ast::Expr::BinOp(either) => is_plain(&either.left) && is_plain(&either.right),
    _ => false,
  }
}

/// The statements and expressions that say more than what they are made of.
impl Walker {
  /// A `def`: its decorators, defaults and annotations are read where it is, its body in a scope of
  /// its own.
  fn visit_function_def(&mut self, def: &ast::StmtFunctionDef) {
    for decorator in &def.decorator_list {
      self.visit_decorator(decorator);
    }
    self.visit_defaults(&def.parameters);
    let annotations = def.parameters.iter().filter_map(|parameter| parameter.annotation());
    for annotation in annotations.chain(def.returns.as_deref()) {
      self.facts.annotates = true;
      self.facts.annotates_objects |= !is_plain(annotation);
    }
    if self.annotations_evaluated {
      // Evaluated where the function is defined, with its type parameters.
      let parent = self.push(Kind::Inline);
      self.bind_type_params(def.type_params.as_deref());
      for parameter in def.parameters.iter() {
        if let Some(annotation) = parameter.annotation() {
          self.visit_expr(annotation);
        }
      }
      if let Some(returns) = &def.returns {
        self.visit_expr(returns);
      }
      self.current = parent;
    }
    self.bind(def.name.as_str());
    let parent = self.push(Kind::Function);
    self.bind_type_params(def.type_params.as_deref());
    self.bind_parameters(&def.parameters);
    // A name read here may be bound by a `try` around the definition only on some paths;
    // what guards the definition does not guard the body.
    let guards = (self.name_guarded, self.name_asked, self.import_guarded);
    (self.name_guarded, self.name_asked, self.import_guarded) = (0, 0, 0);
    let module_getattr = parent == 0 && def.name.as_str() == "__getattr__";
    let outer = std::mem::replace(&mut self.in_module_getattr, module_getattr);
    // It runs later, if at all: what is there where it is defined still is then.
    let body = self.current;
    let added_before = self.added_under.len();
    self.maybe(|this| this.visit_body(&def.body));
    if parent == 0 && self.added_under.len() > added_before {
      self.note_builtins_adder(def, body, added_before);
    }
    self.in_module_getattr = outer;
    (self.name_guarded, self.name_asked, self.import_guarded) = guards;
    self.current = parent;
  }

  /// Notes that `def`, a function of the module whose scope is `body`, adds to the builtins under the names
  /// in [`Walker::added_under`] from `from` on, where its calls say what those are.
  fn note_builtins_adder(&mut self, def: &ast::StmtFunctionDef, body: usize, from: usize) {
    let named_by: Option<Vec<NamedBy>> = self.added_under[from..]
      .iter()
      .map(|variable| match variable {
        Some((scope, name)) if *scope == body && def.decorator_list.is_empty() => named_by(def, name),
        _ => None,
      })
      .collect();
    if let Some(named_by) = named_by {
      self.added_under.truncate(from);
      let function = def.name.as_str();
      self.facts.builtins_adders.extend(named_by.into_iter().map(|named_by| BuiltinsAdder {
        function: function.to_string(),
        named_by,
      }));
    }
  }

  /// A `class`: its decorators and bases are read where it is, its body in a scope of its own.
  fn visit_class_def(&mut self, def: &ast::StmtClassDef) {
    for decorator in &def.decorator_list {
      self.visit_decorator(decorator);
    }
    // Type parameters are in a scope of their own around the class, which its bases and its methods
    // see (8.10.2).
    let outer = self.current;
    if def.type_params.is_some() {
      self.push(Kind::Inline);
      self.bind_type_params(def.type_params.as_deref());
    }
    let around = self.current;
    if let Some(arguments) = &def.arguments {
      self.visit_arguments(arguments);
    }
    self.current = outer;
    self.bind(def.name.as_str());
    self.current = around;
    self.push(Kind::Class);
    let body = self.current;
    self.visit_body(&def.body);
    self.current = outer;
    // `@enum.global_enum` puts the members of the class in its module (Library Reference, `enum`).
    let global_enum = def.decorator_list.iter().any(|decorator| match &decorator.expression {
      ast::Expr::Name(name) => name.id.as_str() == "global_enum",
      ast::Expr::Attribute(attribute) => attribute.attr.as_str() == "global_enum",
      _ => false,
    });
    if global_enum && outer == 0 {
      for name in self.scopes[body].bound.clone() {
        self.bind(&name);
      }
    }
  }

  /// Whether `name` is the module of the builtins, imported under its name or another.
  fn names_builtins(&self, name: &str) -> bool {
    matches!(name, "builtins" | "__builtin__") || self.builtins_as.iter().any(|bound| bound == name)
  }

  /// `import a.b` (7.11).
  fn visit_import(&mut self, import: &ast::StmtImport) {
    for alias in &import.names {
      if self.import_guarded == 0 {
        self.facts.imported_modules.push(ImportedModule {
          name: alias.name.as_str().to_string(),
          range: alias.name.range(),
          maybe_attribute: false,
        });
      }
      let bound = match &alias.asname {
        Some(asname) => asname.as_str(),
        None => alias.name.as_str().split('.').next().unwrap_or_default(),
      };
      if alias.asname.is_some() && matches!(alias.name.as_str(), "builtins" | "__builtin__") {
        self.builtins_as.push(bound.to_string());
      }
      // `import a.b` binds `a`; `import a.b as c` binds `c` to `a.b`.
      self.importing = Some(match &alias.asname {
        Some(_) => alias.name.as_str().to_string(),
        None => bound.to_string(),
      });
      self.bind(bound);
      self.importing = None;
    }
  }

  /// `from a import b` (7.11).
  fn visit_import_from(&mut self, import: &ast::StmtImportFrom) {
    let module = import
      .module
      .as_ref()
      .map(|module| module.as_str().to_string());
    if let (0, 0, Some(name)) = (import.level, self.import_guarded, &import.module) {
      self.facts.imported_modules.push(ImportedModule {
        name: name.as_str().to_string(),
        range: name.range(),
        maybe_attribute: false,
      });
      for alias in import
        .names
        .iter()
        .filter(|alias| alias.name.as_str() != "*")
      {
        self.facts.imported_modules.push(ImportedModule {
          name: format!("{name}.{}", alias.name.as_str()),
          range: alias.name.range(),
          maybe_attribute: true,
        });
      }
    }
    for alias in &import.names {
      if alias.name.as_str() == "*" {
        self.facts.star_imports.push((import.level, module.clone()));
        continue;
      }
      self.bind(alias.asname.as_ref().unwrap_or(&alias.name).as_str());
      if alias.asname.is_some() {
        self.facts.imported_renamed.push(alias.name.as_str().to_string());
      }
      if self.import_guarded == 0 {
        self.facts.from_imports.push(FromImport {
          level: import.level,
          module: module.clone(),
          name: alias.name.as_str().to_string(),
          range: alias.name.range(),
        });
      }
    }
  }

  /// `with suppress(ImportError):` guards its body as a `try` catching it would.
  fn visit_with(&mut self, with: &ast::StmtWith, stmt: &ast::Stmt) {
    let suppressed: Vec<&ast::Expr> = with
      .items
      .iter()
      .filter_map(|item| match &item.context_expr {
        ast::Expr::Call(call)
          if matches!(&*call.func, ast::Expr::Name(name) if name.id.as_str() == "suppress")
            || matches!(&*call.func, ast::Expr::Attribute(attribute) if attribute.attr.as_str() == "suppress") =>
        {
          Some(call.arguments.args.iter())
        }
        _ => None,
      })
      .flatten()
      .collect();
    let names = |caught: &[&str]| {
      suppressed.iter().any(|exception| {
        matches!(exception, ast::Expr::Name(name) if caught.contains(&name.id.as_str()))
      })
    };
    let name_guard = u32::from(names(CATCH_NAME_ERROR));
    let name_asked = u32::from(names(&["NameError"]));
    let import_guard = u32::from(names(CATCH_IMPORT_ERROR));
    self.name_guarded += name_guard;
    self.name_asked += name_asked;
    self.import_guarded += import_guard;
    // Anything in its body may be where it was left, when it suppresses what is raised.
    match suppressed.is_empty() {
      true => visitor::walk_stmt(self, stmt),
      false => self.maybe(|this| visitor::walk_stmt(this, stmt)),
    }
    self.name_guarded -= name_guard;
    self.name_asked -= name_asked;
    self.import_guarded -= import_guard;
  }

  /// An `if`: which of its bodies run on Python 3, and which names each test shows to be there.
  fn visit_if(&mut self, branch: &ast::StmtIf) {
    // Whether which of its bodies runs depends on the version.
    let tests_version = std::iter::once(&*branch.test)
      .chain(
        branch
          .elif_else_clauses
          .iter()
          .filter_map(|clause| clause.test.as_ref()),
      )
      .any(|test| self.versions.mentions(test));
    if tests_version {
      let bodies = std::iter::once(&branch.body)
        .chain(branch.elif_else_clauses.iter().map(|clause| &clause.body));
      for body in bodies {
        if let (Some(first), Some(last)) = (body.first(), body.last()) {
          self
            .facts
            .version_tested
            .push(TextRange::new(first.start(), last.end()));
        }
      }
    }
    // Which of its bodies run only on Python 2.
    for test in std::iter::once(&*branch.test).chain(
      branch
        .elif_else_clauses
        .iter()
        .filter_map(|clause| clause.test.as_ref()),
    ) {
      if self.versions.true_on_py3(test) {
        self.facts.true_on_py3.push(test.range());
      } else if self.versions.false_on_py3(test) {
        self.facts.false_on_py3.push(test.range());
      }
    }
    let mut later_dead = self.versions.true_on_py3(&branch.test);
    if self.versions.false_on_py3(&branch.test)
      && let (Some(first), Some(last)) = (branch.body.first(), branch.body.last())
    {
      self
        .facts
        .py2_only
        .push(TextRange::new(first.start(), last.end()));
    }
    for clause in &branch.elif_else_clauses {
      let dead = later_dead
        || clause
          .test
          .as_ref()
          .is_some_and(|test| self.versions.false_on_py3(test));
      if dead && let (Some(first), Some(last)) = (clause.body.first(), clause.body.last()) {
        self
          .facts
          .py2_only
          .push(TextRange::new(first.start(), last.end()));
      }
      later_dead |= clause
        .test
        .as_ref()
        .is_some_and(|test| self.versions.true_on_py3(test));
    }
    self.visit_expr(&branch.test);
    let mut otherwise = self.shown.clone();
    self.show_by(&branch.test, true);
    let enclosing = self.under;
    self.enter_under(&branch.test, true);
    self.visit_body(&branch.body);
    self.under = enclosing;
    let mut after = std::mem::replace(&mut self.shown, otherwise);
    self.show_by(&branch.test, false);
    self.enter_under(&branch.test, false);
    for clause in &branch.elif_else_clauses {
      let before = self.under;
      if let Some(test) = &clause.test {
        self.visit_expr(test);
      }
      otherwise = self.shown.clone();
      if let Some(test) = &clause.test {
        self.show_by(test, true);
        self.enter_under(test, true);
      }
      self.visit_body(&clause.body);
      if let Some(test) = &clause.test {
        self.under = before;
        self.enter_under(test, false);
      }
      after = on_both(after, self.shown.take());
      // After an `else`, no path is left that took none of them.
      self.shown = otherwise.filter(|_| clause.test.is_some());
      if let Some(test) = &clause.test {
        self.show_by(test, false);
      }
    }
    self.under = enclosing;
    self.shown = on_both(after, self.shown.take());
  }

  /// A `try`, whose handlers may catch a name or a module not being there.
  fn visit_try(&mut self, try_stmt: &ast::StmtTry) {
    let name_guard = u32::from(catches(&try_stmt.handlers, CATCH_NAME_ERROR));
    let name_asked = u32::from(catches_by_name(&try_stmt.handlers, &["NameError"]));
    let import_guard = u32::from(catches(&try_stmt.handlers, CATCH_IMPORT_ERROR));
    self.name_guarded += name_guard;
    self.name_asked += name_asked;
    self.import_guarded += import_guard;
    let before = self.shown.clone();
    self.visit_body(&try_stmt.body);
    self.name_guarded -= name_guard;
    self.name_asked -= name_asked;
    self.import_guarded -= import_guard;
    self.visit_body(&try_stmt.orelse);
    // A handler starts from anywhere in the body: only what was shown before it is there.
    let mut after = self.shown.take();
    for handler in &try_stmt.handlers {
      self.shown = before.clone();
      self.visit_except_handler(handler);
      after = on_both(after, self.shown.take());
    }
    // So does a `finally`, which then goes on only where one of those did.
    self.shown = before;
    self.visit_body(&try_stmt.finalbody);
    let goes_on = self.shown.is_some();
    self.shown = after.filter(|_| goes_on);
  }

  /// A call, some of which bind names, or set attributes, that nothing else in the file shows.
  fn visit_call(&mut self, call: &ast::ExprCall, expr: &ast::Expr) {
    if let Some(name) = asked_of_builtins(expr) {
      self.facts.asked_names.push(name.to_string());
    }
    // `gettext.install()`, `translation.install(names=[...])`.
    if matches!(&*call.func, ast::Expr::Attribute(method) if method.attr.as_str() == "install")
    {
      self
        .facts
        .builtins_added
        .extend(GETTEXT_NAMES.iter().map(|name| name.to_string()));
    }
    if let ast::Expr::Name(callee) = &*call.func {
      self.note_call_of_name(callee.id.as_str(), call);
    }
    visitor::walk_expr(self, expr);
  }

  /// What calling the builtin `callee` may bind or set.
  fn note_call_of_name(&mut self, callee: &str, call: &ast::ExprCall) {
    let no_args = call.arguments.args.is_empty() && call.arguments.keywords.is_empty();
    let literal_name = matches!(
      call.arguments.args.get(1),
      Some(ast::Expr::StringLiteral(_))
    );
    let first = call.arguments.args.first();
    let on_builtins = matches!(first, Some(ast::Expr::Name(name)) if self.names_builtins(name.id.as_str()));
    if callee == "setattr" && on_builtins {
      match call.arguments.args.get(1) {
        Some(ast::Expr::StringLiteral(name)) => {
          self
            .facts
            .builtins_added
            .push(name.value.to_str().to_string());
        }
        Some(ast::Expr::Name(name)) => self.added_under.push(Some((self.current, name.id.as_str().to_string()))),
        _ => self.added_under.push(None),
      }
    }
    if matches!(callee, "setattr" | "delattr")
      && !literal_name
      && let Some(ast::Expr::Name(target)) = first
    {
      self
        .facts
        .dynamic_setattr_targets
        .push(target.id.as_str().to_string());
    }
    if callee == "install" {
      self
        .facts
        .builtins_added
        .extend(GETTEXT_NAMES.iter().map(|name| name.to_string()));
    }
    if callee == "hasattr"
      && let Some(ast::Expr::StringLiteral(name)) = call.arguments.args.get(1)
    {
      self
        .facts
        .probed_attributes
        .push(name.value.to_str().to_string());
      if matches!(first, Some(ast::Expr::Name(object)) if matches!(object.id.as_str(), "self" | "cls")) {
        self
          .facts
          .probed_on_self
          .push(name.value.to_str().to_string());
      }
    }
    match callee {
      "globals" if self.in_module_getattr => {}
      "globals" => {
        self.facts.dynamic = true;
        self.facts.names_unseen |= !self.only_read.contains(&call.range());
        self.facts.binds_unseen = true;
      }
      // Code run in the module's namespace binds names nobody can list. Given a namespace
      // of its own, it binds them there; and on a path only Python 2 takes, it does not
      // run on Python 3.
      "exec" | "eval" | "execfile" => {
        self.facts.executes |= callee == "exec";
        let namespace = call.arguments.args.get(1).or_else(|| {
          call
            .arguments
            .keywords
            .iter()
            .find(|keyword| {
              keyword
                .arg
                .as_ref()
                .is_some_and(|arg| arg.as_str() == "globals")
            })
            .map(|keyword| &keyword.value)
        });
        let py2_only = !self.python2
          && self
            .facts
            .py2_only
            .iter()
            .any(|range| range.contains_range(call.range()));
        if !py2_only && namespace.is_none_or(may_be_module_namespace) {
          self.facts.dynamic = true;
          self.facts.names_unseen = true;
          self.facts.binds_unseen = true;
        }
      }
      "setattr" | "delattr" if !literal_name => match first {
        Some(ast::Expr::Name(target)) => {
          self
            .set_by_name_on
            .push((self.current, target.id.as_str().to_string()));
        }
        Some(ast::Expr::Attribute(_)) => self.facts.sets_attributes_on_held = true,
        _ => {
          self.facts.sets_module_attributes = true;
          self.facts.sets_attributes_by_name = true;
        }
      },
      "locals" | "vars" if no_args => {
        if self.current == 0 {
          self.facts.dynamic = true;
          self.facts.names_unseen = true;
          self.facts.binds_unseen = true;
        } else {
          self.scopes[self.current].dynamic = true;
        }
      }
      _ => {}
    }
  }
}

impl<'a> Visitor<'a> for Walker {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    // `self._x += 1` reads `_x` as well as setting it.
    if let ast::Stmt::AugAssign(assign) = stmt
      && let ast::Expr::Attribute(attribute) = &*assign.target
      && is_private(attribute.attr.as_str())
    {
      self.facts.private_reads.insert(attribute.attr.to_string());
    }
    match stmt {
      ast::Stmt::FunctionDef(def) => self.visit_function_def(def),
      ast::Stmt::ClassDef(def) => self.visit_class_def(def),
      ast::Stmt::Import(import) => self.visit_import(import),
      ast::Stmt::ImportFrom(import) => self.visit_import_from(import),
      ast::Stmt::AnnAssign(assign) => {
        self.facts.annotates = true;
        self.facts.annotates_objects |= !is_plain(&assign.annotation);
        if let Some(value) = &assign.value {
          self.visit_expr(value);
        }
        self.visit_expr(&assign.target);
        // In a function body an annotation is never evaluated; elsewhere it is.
        if self.annotations_evaluated && self.scopes[self.current].kind != Kind::Function {
          self.visit_expr(&assign.annotation);
        }
      }
      ast::Stmt::With(with) => self.visit_with(with, stmt),
      ast::Stmt::If(branch) => self.visit_if(branch),
      ast::Stmt::For(_) | ast::Stmt::While(_) | ast::Stmt::Match(_) => {
        self.maybe(|this| visitor::walk_stmt(this, stmt));
      }
      ast::Stmt::Return(_) | ast::Stmt::Raise(_) | ast::Stmt::Break(_) | ast::Stmt::Continue(_) => {
        visitor::walk_stmt(self, stmt);
        self.shown = None;
      }
      ast::Stmt::Expr(inner) if ends_the_program(&inner.value) => {
        visitor::walk_stmt(self, stmt);
        self.shown = None;
      }
      // `type Alias[T] = value`: the value is evaluated only when asked for.
      ast::Stmt::TypeAlias(alias) => {
        if let ast::Expr::Name(name) = &*alias.name {
          self.bind(name.id.as_str());
        }
      }
      ast::Stmt::Assign(assign)
        if self.current == 0
          && matches!(assign.targets.as_slice(), [ast::Expr::Name(name)] if name.id.as_str() == "__all__") =>
      {
        let items: Option<Vec<&ast::Expr>> = match &*assign.value {
          ast::Expr::List(list) => Some(list.elts.iter().collect()),
          ast::Expr::Tuple(tuple) => Some(tuple.elts.iter().collect()),
          _ => None,
        };
        let names: Option<Vec<String>> = items.and_then(|items| {
          items
            .into_iter()
            .map(|item| match item {
              ast::Expr::StringLiteral(name) => Some(name.value.to_str().to_string()),
              _ => None,
            })
            .collect()
        });
        match names {
          Some(names) if self.facts.all_names.is_none() && !self.facts.all_unknown => {
            self.facts.all_names = Some(names);
          }
          _ => {
            self.facts.all_names = None;
            self.facts.all_unknown = true;
          }
        }
        visitor::walk_stmt(self, stmt);
      }
      // `PY3K = sys.version_info >= (3,)`, `_ver = sys.version_info`.
      ast::Stmt::Assign(assign)
        if self.current == 0 && matches!(assign.targets.as_slice(), [ast::Expr::Name(_)]) =>
      {
        if let [ast::Expr::Name(name)] = assign.targets.as_slice() {
          let name = name.id.as_str().to_string();
          if self.versions.false_on_py3(&assign.value) {
            self.versions.py2.insert(name);
          } else if self.versions.true_on_py3(&assign.value) {
            self.versions.py3.insert(name);
          } else if self.versions.is_version_info(&assign.value) {
            self.versions.version_info.insert(name);
          } else if self.versions.mentions(&assign.value) {
            self.versions.tests.insert(name);
          }
        }
        visitor::walk_stmt(self, stmt);
      }
      ast::Stmt::AugAssign(assign)
        if self.current == 0
          && matches!(&*assign.target, ast::Expr::Name(name) if name.id.as_str() == "__all__") =>
      {
        self.facts.all_names = None;
        self.facts.all_unknown = true;
        visitor::walk_stmt(self, stmt);
      }
      ast::Stmt::Global(global) => {
        for name in &global.names {
          self.scopes[self.current]
            .globals
            .insert(name.as_str().to_string());
        }
      }
      ast::Stmt::Try(try_stmt) => self.visit_try(try_stmt),
      _ => visitor::walk_stmt(self, stmt),
    }
  }

  /// Annotations are read where they are evaluated, which is decided where they are met; a
  /// quoted one is a string, read by nobody.
  fn visit_annotation(&mut self, _: &'a ast::Expr) {}

  fn visit_type_param(&mut self, _: &'a ast::TypeParam) {}

  fn visit_except_handler(&mut self, handler: &'a ast::ExceptHandler) {
    let ast::ExceptHandler::ExceptHandler(inner) = handler;
    if let Some(name) = &inner.name {
      self.bind(name.as_str());
    }
    visitor::walk_except_handler(self, handler);
  }

  fn visit_pattern(&mut self, pattern: &'a ast::Pattern) {
    let bound = match pattern {
      ast::Pattern::MatchAs(pattern) => pattern.name.as_ref(),
      ast::Pattern::MatchStar(pattern) => pattern.name.as_ref(),
      ast::Pattern::MatchMapping(pattern) => pattern.rest.as_ref(),
      _ => None,
    };
    if let Some(name) = bound {
      self.bind(name.as_str());
    }
    visitor::walk_pattern(self, pattern);
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    self.note_private(expr);
    // `builtins.__dict__["name"] = value` says which name it adds.
    if let ast::Expr::Subscript(subscript) = expr
      && subscript.ctx == ExprContext::Store
      && is_builtins_dict(&subscript.value)
      && let ast::Expr::StringLiteral(name) = &*subscript.slice
    {
      self.only_read.insert(subscript.value.range());
      self.facts.builtins_added.push(name.value.to_str().to_string());
    }
    if let Some((namespace, asked)) = namespace_only_read(expr) {
      self.only_read.insert(namespace.range());
      // One the file asks for may be given from outside.
      self.facts.asked_names.extend(asked.map(str::to_string));
    }
    // `__all__.append("name")` and the like: what it lists is no longer what was written.
    if let ast::Expr::Attribute(attribute) = expr
      && self.current == 0
      && matches!(&*attribute.value, ast::Expr::Name(name) if name.id.as_str() == "__all__")
      && matches!(
        attribute.attr.as_str(),
        "append" | "extend" | "insert" | "remove" | "pop" | "clear" | "__iadd__"
      )
    {
      self.facts.all_names = None;
      self.facts.all_unknown = true;
    }
    match expr {
      ast::Expr::Name(name) => match name.ctx {
        ExprContext::Load => {
          let id = name.id.as_str();
          if id == "__builtins__" {
            self.facts.dynamic = true;
            self.facts.names_unseen |= !self.only_read.contains(&name.range());
            self.facts.binds_unseen = true;
          }
          if self.name_guarded > 0 {
            if self.name_asked > 0 {
              self.facts.asked_names.push(id.to_string());
            }
            self.show(id);
          } else if self.shown.as_ref().is_some_and(|shown| !shown.contains(id)) {
            // One the code never gets to (past a `raise` on every path) raises nothing.
            self.reads.push(Read {
              scope: self.current,
              name: id.to_string(),
              range: name.range(),
              under: self.under,
            });
          }
        }
        _ => self.bind(name.id.as_str()),
      },
      ast::Expr::BoolOp(boolop) => {
        let is_and = boolop.op == ast::BoolOp::And;
        if is_and
          && let Some(position) = boolop
          .values
          .iter()
          .position(|value| self.versions.false_on_py3(value))
          && let (Some(first), Some(last)) = (boolop.values.get(position + 1), boolop.values.last())
        {
          self
            .facts
            .py2_only
            .push(TextRange::new(first.start(), last.end()));
        }
        // Each value after the first is worked out only where those before it were true, for an
        // `and`, or false, for an `or`.
        if let [first, rest @ ..] = boolop.values.as_slice() {
          self.visit_expr(first);
          let enclosing = self.under;
          self.maybe(|this| {
            this.show_by(first, is_and);
            this.enter_under(first, is_and);
            for value in rest {
              this.visit_expr(value);
              this.show_by(value, is_and);
              this.enter_under(value, is_and);
            }
          });
          self.under = enclosing;
        }
      }
      ast::Expr::If(conditional) => {
        if self.versions.false_on_py3(&conditional.test) {
          self.facts.py2_only.push(conditional.body.range());
        }
        self.visit_expr(&conditional.test);
        for (value, outcome) in [(&conditional.body, true), (&conditional.orelse, false)] {
          self.maybe(|this| {
            this.show_by(&conditional.test, outcome);
            let enclosing = this.under;
            this.enter_under(&conditional.test, outcome);
            this.visit_expr(value);
            this.under = enclosing;
          });
        }
      }
      ast::Expr::Named(named) => {
        self.visit_expr(&named.value);
        if let ast::Expr::Name(target) = &*named.target {
          self.bind_walrus(target.id.as_str());
        }
      }
      ast::Expr::Lambda(lambda) => {
        if let Some(parameters) = &lambda.parameters {
          self.visit_defaults(parameters);
        }
        let parent = self.push(Kind::Inline);
        if let Some(parameters) = &lambda.parameters {
          self.bind_parameters(parameters);
        }
        self.maybe(|this| this.visit_expr(&lambda.body));
        self.current = parent;
      }
      ast::Expr::ListComp(comp) if self.python2 => {
        for generator in &comp.generators {
          self.visit_expr(&generator.iter);
          self.visit_expr(&generator.target);
          for condition in &generator.ifs {
            self.visit_expr(condition);
          }
        }
        self.visit_expr(&comp.elt);
      }
      ast::Expr::ListComp(comp) => self.visit_comprehension_scope(&comp.generators, &[&comp.elt]),
      ast::Expr::SetComp(comp) => self.visit_comprehension_scope(&comp.generators, &[&comp.elt]),
      ast::Expr::Generator(comp) => self.visit_comprehension_scope(&comp.generators, &[&comp.elt]),
      ast::Expr::DictComp(comp) => {
        let produced: Vec<&ast::Expr> = comp
          .key
          .as_deref()
          .into_iter()
          .chain([&*comp.value])
          .collect();
        self.visit_comprehension_scope(&comp.generators, &produced)
      }
      // `sys.modules.get("app", default)`: the module of that name, if it is there.
      ast::Expr::Call(call)
        if matches!(&*call.func, ast::Expr::Attribute(method)
          if method.attr.as_str() == "get" && is_sys_modules(&method.value))
          && matches!(call.arguments.args.first(), Some(ast::Expr::StringLiteral(_))) =>
      {
        if let Some(ast::Expr::StringLiteral(key)) = call.arguments.args.first() {
          self
            .facts
            .sys_modules_keys
            .push(key.value.to_str().to_string());
        }
        for arg in &call.arguments.args {
          self.visit_expr(arg);
        }
        for keyword in &call.arguments.keywords {
          self.visit_expr(&keyword.value);
        }
      }
      ast::Expr::Call(call) => self.visit_call(call, expr),
      // `sys._getframe().f_globals`: the module's names, to be written to under any name.
      ast::Expr::Attribute(attribute) if attribute.attr.as_str() == "f_globals" => {
        self.facts.dynamic = true;
        self.facts.names_unseen = true;
        self.facts.binds_unseen = true;
        visitor::walk_expr(self, expr);
      }
      ast::Expr::Attribute(attribute)
        if attribute.attr.as_str() == "modules"
          && matches!(&*attribute.value, ast::Expr::Name(object) if object.id.as_str() == "sys") =>
      {
        // A module, this one included, may be given names through it, where the file sets
        // something on what it reads (counted once the file is walked). Rarely its own: what it
        // reads that nothing binds is still said, as a warning (see `reaches_sys_modules`).
        self.facts.reaches_sys_modules = true;
        visitor::walk_expr(self, expr);
      }
      ast::Expr::Attribute(attribute)
        if matches!(attribute.attr.as_str(), "meta_path" | "path_hooks")
          && matches!(&*attribute.value, ast::Expr::Name(object) if object.id.as_str() == "sys") =>
      {
        self.facts.reaches_import_hooks = true;
        visitor::walk_expr(self, expr);
      }
      // `sys.modules[__name__]`: this module, reached by name.
      ast::Expr::Subscript(subscript)
        if matches!(&*subscript.slice, ast::Expr::Name(name) if name.id.as_str() == "__name__")
          && matches!(&*subscript.value, ast::Expr::Attribute(attribute)
            if attribute.attr.as_str() == "modules"
              && matches!(&*attribute.value, ast::Expr::Name(object) if object.id.as_str() == "sys")) =>
      {
        self.facts.binds_unseen = true;
        self.facts.dynamic = true;
        self.facts.names_unseen = true;
        visitor::walk_expr(self, expr);
      }
      // `sys.modules["app"]`: this module, if that is its name. Read, only the module of that
      // name; written, any may be read under it later.
      ast::Expr::Subscript(subscript)
        if matches!(&*subscript.slice, ast::Expr::StringLiteral(_))
          && is_sys_modules(&subscript.value) =>
      {
        if let ast::Expr::StringLiteral(key) = &*subscript.slice {
          self
            .facts
            .sys_modules_keys
            .push(key.value.to_str().to_string());
          if subscript.ctx != ExprContext::Load {
            self.facts.sys_modules_replaced.push(key.value.to_str().to_string());
          }
        }
        if subscript.ctx != ExprContext::Load {
          visitor::walk_expr(self, expr);
        }
      }
      // `"app" in sys.modules`: whether it was imported; no module is reached.
      ast::Expr::Compare(compare)
        if matches!(&*compare.ops, [ast::CmpOp::In | ast::CmpOp::NotIn])
          && matches!(&*compare.operands, [_, modules] if is_sys_modules(modules)) =>
      {
        self.visit_expr(&compare.operands[0]);
      }
      // `builtins.__dict__[name] = ...`, `builtins.__dict__.update(...)`.
      ast::Expr::Attribute(attribute) if is_builtins_dict(expr) => {
        self.facts.builtins_added_unseen |= !self.only_read.contains(&attribute.range());
        visitor::walk_expr(self, expr);
      }
      ast::Expr::Attribute(attribute) if attribute.ctx == ExprContext::Store => {
        if let ast::Expr::Name(object) = &*attribute.value
          && self.names_builtins(object.id.as_str())
        {
          self
            .facts
            .builtins_added
            .push(attribute.attr.as_str().to_string());
        }
        visitor::walk_expr(self, expr);
      }
      _ => visitor::walk_expr(self, expr),
    }
  }
}

/// What a file says about the version of Python: names set to a test of it, and names for
/// `sys.version_info`.
#[derive(Debug, Default)]
struct Versions {
  /// Flags that are false on Python 3 (`is_py2 = sys.version_info[0] == 2`).
  py2: HashSet<String>,
  /// Flags that are true on Python 3 (`PY3K = sys.version_info >= (3,)`).
  py3: HashSet<String>,
  /// Names for `sys.version_info` (`_ver = sys.version_info`).
  version_info: HashSet<String>,
  /// Other names set to something that asks the version (`PY38 = sys.version_info >= (3, 8)`).
  tests: HashSet<String>,
}

/// Whether `namespace`, given to `exec` or `eval`, may be the module's own: `globals()`,
/// `vars()`, `locals()`, or something's `__dict__` (a module's, say).
fn may_be_module_namespace(namespace: &ast::Expr) -> bool {
  match namespace {
    ast::Expr::Call(call) => matches!(&*call.func, ast::Expr::Name(name)
      if matches!(name.id.as_str(), "globals" | "vars" | "locals")),
    ast::Expr::Attribute(attribute) => matches!(
      attribute.attr.as_str(),
      "__dict__" | "__globals__" | "f_globals"
    ),
    _ => false,
  }
}

/// Flag names that mean "this is Python 2", or 3, by convention.
const PY2_FLAGS: &[&str] = &["PY2", "is_py2", "IS_PY2", "PY_2", "PYTHON2"];
const PY3_FLAGS: &[&str] = &["PY3", "is_py3", "IS_PY3", "PY3K", "PY_3", "PYTHON3"];

impl Versions {
  fn flag(&self, test: &ast::Expr, names: &[&str], set: &HashSet<String>) -> bool {
    match test {
      ast::Expr::Name(name) => names.contains(&name.id.as_str()) || set.contains(name.id.as_str()),
      ast::Expr::Attribute(attribute) => names.contains(&attribute.attr.as_str()),
      _ => false,
    }
  }

  /// Whether `test` is certainly false on Python 3: `PY2`, `six.PY2`, `sys.version_info[0] == 2`,
  /// `sys.version_info < (3,)`, `bytes is str`, and what is built from those with `not`, `and`
  /// and `or`.
  fn false_on_py3(&self, test: &ast::Expr) -> bool {
    match test {
      ast::Expr::Name(_) | ast::Expr::Attribute(_) => self.flag(test, PY2_FLAGS, &self.py2),
      ast::Expr::UnaryOp(unary) if unary.op == ast::UnaryOp::Not => {
        self.true_on_py3(&unary.operand)
      }
      ast::Expr::BoolOp(boolop) => match boolop.op {
        ast::BoolOp::And => boolop.values.iter().any(|value| self.false_on_py3(value)),
        ast::BoolOp::Or => boolop.values.iter().all(|value| self.false_on_py3(value)),
      },
      ast::Expr::Compare(compare) => self.version_test(compare) == Some(false),
      _ => false,
    }
  }

  /// Whether `test` is certainly true on Python 3: `PY3`, `six.PY3`, `sys.version_info[0] == 3`,
  /// `sys.version_info >= (3,)`, and what is built from those.
  fn true_on_py3(&self, test: &ast::Expr) -> bool {
    match test {
      ast::Expr::Name(_) | ast::Expr::Attribute(_) => self.flag(test, PY3_FLAGS, &self.py3),
      ast::Expr::UnaryOp(unary) if unary.op == ast::UnaryOp::Not => {
        self.false_on_py3(&unary.operand)
      }
      ast::Expr::BoolOp(boolop) => match boolop.op {
        ast::BoolOp::And => boolop.values.iter().all(|value| self.true_on_py3(value)),
        ast::BoolOp::Or => boolop.values.iter().any(|value| self.true_on_py3(value)),
      },
      ast::Expr::Compare(compare) => self.version_test(compare) == Some(true),
      _ => false,
    }
  }

  /// Whether `expr` asks which version of Python is running: it reads `sys.version_info`,
  /// `sys.version`, `sys.hexversion`, `platform.python_version()`, or a name for one of them
  /// or for a test of them (`PY2`, `six.PY3`).
  fn mentions(&self, expr: &ast::Expr) -> bool {
    ruff_python_ast::helpers::any_over_expr(expr, |expr| match expr {
      ast::Expr::Name(name) => {
        let name = name.id.as_str();
        PY2_FLAGS.contains(&name)
          || PY3_FLAGS.contains(&name)
          || self.py2.contains(name)
          || self.py3.contains(name)
          || self.version_info.contains(name)
          || self.tests.contains(name)
      }
      ast::Expr::Attribute(attribute) => {
        let attr = attribute.attr.as_str();
        PY2_FLAGS.contains(&attr)
          || PY3_FLAGS.contains(&attr)
          || matches!(
            attr,
            "version_info" | "version" | "hexversion" | "python_version" | "python_version_tuple"
          ) && matches!(&*attribute.value, ast::Expr::Name(module)
            if matches!(module.id.as_str(), "sys" | "platform"))
      }
      _ => false,
    })
  }

  /// `sys.version_info`, a name for it, or a slice of it (`sys.version_info[:2]`).
  fn is_version_info(&self, expr: &ast::Expr) -> bool {
    match expr {
      ast::Expr::Attribute(attribute) => {
        attribute.attr.as_str() == "version_info"
          && matches!(&*attribute.value, ast::Expr::Name(sys) if sys.id.as_str() == "sys")
      }
      ast::Expr::Name(name) => self.version_info.contains(name.id.as_str()),
      ast::Expr::Subscript(subscript) => {
        matches!(&*subscript.slice, ast::Expr::Slice(_)) && self.is_version_info(&subscript.value)
      }
      _ => false,
    }
  }

  /// What a comparison that tells Python 2 from 3 gives on Python 3, when it is one: of the
  /// major version with a number, of `sys.version_info` with a tuple that differs from it in
  /// the major version or is `(3,)` followed by zeros, of `sys.hexversion` with `0x03000000`,
  /// and `bytes is str`.
  fn version_test(&self, compare: &ast::ExprCompare) -> Option<bool> {
    let ([op], [left, right]) = (&*compare.ops, &*compare.operands) else {
      return None;
    };
    let int = |expr: &ast::Expr| match expr {
      ast::Expr::NumberLiteral(number) => match &number.value {
        ast::Number::Int(int) => int.as_i64(),
        _ => None,
      },
      _ => None,
    };
    let name = |expr: &ast::Expr| match expr {
      ast::Expr::Name(name) => Some(name.id.as_str().to_string()),
      _ => None,
    };
    // `bytes is str`: true on Python 2 only.
    if let (Some(a), Some(b)) = (name(left), name(right))
      && matches!(
        (a.as_str(), b.as_str()),
        ("bytes", "str") | ("str", "bytes")
      )
    {
      return match op {
        ast::CmpOp::Is | ast::CmpOp::Eq => Some(false),
        ast::CmpOp::IsNot | ast::CmpOp::NotEq => Some(true),
        _ => None,
      };
    }
    // `sys.hexversion` against the first Python 3.
    if matches!(left, ast::Expr::Attribute(attribute)
      if attribute.attr.as_str() == "hexversion"
        && matches!(&*attribute.value, ast::Expr::Name(sys) if sys.id.as_str() == "sys"))
    {
      let other = int(right)?;
      if other > 0x0300_0000 {
        return None;
      }
      return match op {
        ast::CmpOp::Lt => Some(false),
        ast::CmpOp::GtE => Some(true),
        ast::CmpOp::Gt if other < 0x0300_0000 => Some(true),
        ast::CmpOp::LtE if other < 0x0300_0000 => Some(false),
        _ => None,
      };
    }
    // `sys.version_info[0]` or `sys.version_info.major` against a number.
    let major = match left {
      ast::Expr::Subscript(subscript)
        if self.is_version_info(&subscript.value) && int(&subscript.slice) == Some(0) =>
      {
        true
      }
      ast::Expr::Attribute(attribute)
        if attribute.attr.as_str() == "major" && self.is_version_info(&attribute.value) =>
      {
        true
      }
      _ => false,
    };
    let (actual, other) = if major {
      (3, int(right)?)
    } else if self.is_version_info(left) {
      let ast::Expr::Tuple(tuple) = right else {
        return None;
      };
      let first = int(tuple.elts.first()?)?;
      if first == 3 {
        // `(3,)`, `(3, 0)`, `(3, 0, 0)` come before every Python 3 version; `(3, 4)` depends
        // on which.
        let zeros = tuple.elts[1..].iter().all(|item| int(item) == Some(0));
        if !zeros {
          return None;
        }
        return Some(matches!(
          op,
          ast::CmpOp::Gt | ast::CmpOp::GtE | ast::CmpOp::NotEq
        ));
      }
      (3, first)
    } else {
      return None;
    };
    Some(match op {
      ast::CmpOp::Eq => actual == other,
      ast::CmpOp::NotEq => actual != other,
      ast::CmpOp::Lt => actual < other,
      ast::CmpOp::LtE => actual <= other,
      ast::CmpOp::Gt => actual > other,
      ast::CmpOp::GtE => actual >= other,
      _ => return None,
    })
  }
}
