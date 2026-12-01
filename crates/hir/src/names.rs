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
  pub unresolved: Vec<(String, TextRange)>,
  /// Every name bound at module level, by any statement, or by `global` in a function.
  pub module_names: Vec<String>,
  /// `from <dots><module> import *`.
  pub star_imports: Vec<(u32, Option<String>)>,
  /// `from <dots><module> import name`, outside a `try` that catches a failed import: each
  /// imported name with where it is written.
  pub from_imports: Vec<FromImport>,
  /// The file can bind module-level names in ways that are not written as bindings: `exec`,
  /// `eval`, `globals()`, `locals()` at module level, `__builtins__`.
  pub dynamic: bool,
  /// The file may set attributes on modules by name: it calls `setattr` or `delattr` with a
  /// name that is not written out, or reaches into `sys.modules`.
  pub sets_module_attributes: bool,
  /// Names the file adds to the builtins: `builtins.name = ...`.
  pub builtins_added: Vec<String>,
  /// Code that runs only on Python 2: a branch whose test is certainly false on Python 3
  /// (`if six.PY2:`, the `else` of `if PY3:`), and what follows such a test in an `and`.
  pub py2_only: Vec<TextRange>,
  /// Attribute names asked about with `hasattr(object, "name")`, anywhere in the file.
  pub probed_attributes: Vec<String>,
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
}

struct Walker {
  scopes: Vec<Scope>,
  current: usize,
  reads: Vec<Read>,
  /// Inside a `try` body whose handlers catch a `NameError`.
  name_guarded: u32,
  /// Inside a `try` body whose handlers catch a failed import.
  import_guarded: u32,
  /// Inside the module's own `__getattr__`, which the checker follows for each name it is
  /// asked for: what it does with `globals()` is seen there.
  in_module_getattr: bool,
  /// Annotations are evaluated where they are written: there is no
  /// `from __future__ import annotations`.
  annotations_evaluated: bool,
  facts: NameFacts,
}

/// Works out what `body`, a module, binds and reads.
pub(crate) fn name_facts(body: &[ast::Stmt]) -> NameFacts {
  let mut walker = Walker {
    scopes: vec![Scope {
      kind: Kind::Module,
      parent: None,
      bound: HashSet::new(),
      globals: HashSet::new(),
      dynamic: false,
    }],
    current: 0,
    reads: Vec::new(),
    name_guarded: 0,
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
  let mut module_names: Vec<String> = walker.scopes[0].bound.iter().cloned().collect();
  module_names.sort();
  facts.module_names = module_names;
  if !facts.dynamic {
    for read in &walker.reads {
      if !walker.resolves(read.scope, &read.name) && !is_builtin(&read.name) {
        facts.unresolved.push((read.name.clone(), read.range));
      }
    }
  }
  facts
}

impl Walker {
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
    for (index, generator) in generators.iter().enumerate() {
      if index > 0 {
        self.visit_expr(&generator.iter);
      }
      self.visit_expr(&generator.target);
      for condition in &generator.ifs {
        self.visit_expr(condition);
      }
    }
    for expr in produced {
      self.visit_expr(expr);
    }
    self.current = parent;
  }
}

/// Whether one of `handlers` catches an exception named in `caught`.
fn catches(handlers: &[ast::ExceptHandler], caught: &[&str]) -> bool {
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
      .is_none_or(|exception| names(exception, caught))
  })
}

impl<'a> Visitor<'a> for Walker {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      ast::Stmt::FunctionDef(def) => {
        for decorator in &def.decorator_list {
          self.visit_decorator(decorator);
        }
        self.visit_defaults(&def.parameters);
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
        let guards = (self.name_guarded, self.import_guarded);
        (self.name_guarded, self.import_guarded) = (0, 0);
        let module_getattr = parent == 0 && def.name.as_str() == "__getattr__";
        let outer = std::mem::replace(&mut self.in_module_getattr, module_getattr);
        self.visit_body(&def.body);
        self.in_module_getattr = outer;
        (self.name_guarded, self.import_guarded) = guards;
        self.current = parent;
      }
      ast::Stmt::ClassDef(def) => {
        for decorator in &def.decorator_list {
          self.visit_decorator(decorator);
        }
        if let Some(arguments) = &def.arguments {
          self.visit_arguments(arguments);
        }
        self.bind(def.name.as_str());
        let parent = self.push(Kind::Class);
        self.bind_type_params(def.type_params.as_deref());
        self.visit_body(&def.body);
        self.current = parent;
      }
      ast::Stmt::Import(import) => {
        for alias in &import.names {
          let bound = match &alias.asname {
            Some(asname) => asname.as_str(),
            None => alias.name.as_str().split('.').next().unwrap_or_default(),
          };
          self.bind(bound);
        }
      }
      ast::Stmt::ImportFrom(import) => {
        let module = import
          .module
          .as_ref()
          .map(|module| module.as_str().to_string());
        for alias in &import.names {
          if alias.name.as_str() == "*" {
            self.facts.star_imports.push((import.level, module.clone()));
            continue;
          }
          self.bind(alias.asname.as_ref().unwrap_or(&alias.name).as_str());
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
      ast::Stmt::AnnAssign(assign) => {
        if let Some(value) = &assign.value {
          self.visit_expr(value);
        }
        self.visit_expr(&assign.target);
        // In a function body an annotation is never evaluated; elsewhere it is.
        if self.annotations_evaluated && self.scopes[self.current].kind != Kind::Function {
          self.visit_expr(&assign.annotation);
        }
      }
      ast::Stmt::If(branch) => {
        // Which of its bodies run only on Python 2.
        let mut later_dead = true_on_py3(&branch.test);
        if false_on_py3(&branch.test)
          && let (Some(first), Some(last)) = (branch.body.first(), branch.body.last())
        {
          self
            .facts
            .py2_only
            .push(TextRange::new(first.start(), last.end()));
        }
        for clause in &branch.elif_else_clauses {
          let dead = later_dead || clause.test.as_ref().is_some_and(false_on_py3);
          if dead && let (Some(first), Some(last)) = (clause.body.first(), clause.body.last()) {
            self
              .facts
              .py2_only
              .push(TextRange::new(first.start(), last.end()));
          }
          later_dead |= clause.test.as_ref().is_some_and(true_on_py3);
        }
        visitor::walk_stmt(self, stmt);
      }
      ast::Stmt::Global(global) => {
        for name in &global.names {
          self.scopes[self.current]
            .globals
            .insert(name.as_str().to_string());
        }
      }
      ast::Stmt::Try(try_stmt) => {
        let name_guard = u32::from(catches(&try_stmt.handlers, CATCH_NAME_ERROR));
        let import_guard = u32::from(catches(&try_stmt.handlers, CATCH_IMPORT_ERROR));
        self.name_guarded += name_guard;
        self.import_guarded += import_guard;
        self.visit_body(&try_stmt.body);
        self.name_guarded -= name_guard;
        self.import_guarded -= import_guard;
        for handler in &try_stmt.handlers {
          self.visit_except_handler(handler);
        }
        self.visit_body(&try_stmt.orelse);
        self.visit_body(&try_stmt.finalbody);
      }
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
    match expr {
      ast::Expr::Name(name) => match name.ctx {
        ExprContext::Load => {
          let id = name.id.as_str();
          if id == "__builtins__" {
            self.facts.dynamic = true;
          }
          if self.name_guarded == 0 {
            self.reads.push(Read {
              scope: self.current,
              name: id.to_string(),
              range: name.range(),
            });
          }
        }
        _ => self.bind(name.id.as_str()),
      },
      ast::Expr::BoolOp(boolop) if boolop.op == ast::BoolOp::And => {
        if let Some(position) = boolop.values.iter().position(false_on_py3)
          && let (Some(first), Some(last)) = (boolop.values.get(position + 1), boolop.values.last())
        {
          self
            .facts
            .py2_only
            .push(TextRange::new(first.start(), last.end()));
        }
        visitor::walk_expr(self, expr);
      }
      ast::Expr::If(conditional) if false_on_py3(&conditional.test) => {
        self.facts.py2_only.push(conditional.body.range());
        visitor::walk_expr(self, expr);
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
        self.visit_expr(&lambda.body);
        self.current = parent;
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
      ast::Expr::Call(call) => {
        if let ast::Expr::Name(callee) = &*call.func {
          let no_args = call.arguments.args.is_empty() && call.arguments.keywords.is_empty();
          let literal_name = matches!(
            call.arguments.args.get(1),
            Some(ast::Expr::StringLiteral(_))
          );
          if callee.id.as_str() == "hasattr"
            && let Some(ast::Expr::StringLiteral(name)) = call.arguments.args.get(1)
          {
            self
              .facts
              .probed_attributes
              .push(name.value.to_str().to_string());
          }
          match callee.id.as_str() {
            "globals" if self.in_module_getattr => {}
            "exec" | "eval" | "execfile" | "globals" => self.facts.dynamic = true,
            "setattr" | "delattr" if !literal_name => self.facts.sets_module_attributes = true,
            "locals" | "vars" if no_args => {
              if self.current == 0 {
                self.facts.dynamic = true;
              } else {
                self.scopes[self.current].dynamic = true;
              }
            }
            _ => {}
          }
        }
        visitor::walk_expr(self, expr);
      }
      ast::Expr::Attribute(attribute)
        if attribute.attr.as_str() == "modules"
          && matches!(&*attribute.value, ast::Expr::Name(object) if object.id.as_str() == "sys") =>
      {
        self.facts.sets_module_attributes = true;
        visitor::walk_expr(self, expr);
      }
      ast::Expr::Attribute(attribute) if attribute.ctx == ExprContext::Store => {
        if let ast::Expr::Name(object) = &*attribute.value
          && matches!(object.id.as_str(), "builtins" | "__builtin__")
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

/// Whether `test` is certainly false on Python 3: `PY2`, `six.PY2`, `sys.version_info[0] == 2`,
/// `sys.version_info < (3,)`, and what is built from those with `not`, `and` and `or`.
fn false_on_py3(test: &ast::Expr) -> bool {
  match test {
    ast::Expr::Name(name) => name.id.as_str() == "PY2",
    ast::Expr::Attribute(attribute) => attribute.attr.as_str() == "PY2",
    ast::Expr::UnaryOp(unary) if unary.op == ast::UnaryOp::Not => true_on_py3(&unary.operand),
    ast::Expr::BoolOp(boolop) => match boolop.op {
      ast::BoolOp::And => boolop.values.iter().any(false_on_py3),
      ast::BoolOp::Or => boolop.values.iter().all(false_on_py3),
    },
    ast::Expr::Compare(compare) => major_version_test(compare) == Some(false),
    _ => false,
  }
}

/// Whether `test` is certainly true on Python 3: `PY3`, `six.PY3`, `sys.version_info[0] == 3`,
/// `sys.version_info >= (3,)`, and what is built from those.
fn true_on_py3(test: &ast::Expr) -> bool {
  match test {
    ast::Expr::Name(name) => name.id.as_str() == "PY3",
    ast::Expr::Attribute(attribute) => attribute.attr.as_str() == "PY3",
    ast::Expr::UnaryOp(unary) if unary.op == ast::UnaryOp::Not => false_on_py3(&unary.operand),
    ast::Expr::BoolOp(boolop) => match boolop.op {
      ast::BoolOp::And => boolop.values.iter().all(true_on_py3),
      ast::BoolOp::Or => boolop.values.iter().any(true_on_py3),
    },
    ast::Expr::Compare(compare) => major_version_test(compare) == Some(true),
    _ => false,
  }
}

/// What a comparison of the major version of Python with a number, or of `sys.version_info`
/// with a tuple that differs from it in the major version, gives on Python 3.
fn major_version_test(compare: &ast::ExprCompare) -> Option<bool> {
  let ([op], [left, right]) = (&*compare.ops, &*compare.operands) else {
    return None;
  };
  let is_version_info = |expr: &ast::Expr| {
    matches!(expr, ast::Expr::Attribute(attribute)
      if attribute.attr.as_str() == "version_info"
        && matches!(&*attribute.value, ast::Expr::Name(sys) if sys.id.as_str() == "sys"))
  };
  let int = |expr: &ast::Expr| match expr {
    ast::Expr::NumberLiteral(number) => match &number.value {
      ast::Number::Int(int) => int.as_i64(),
      _ => None,
    },
    _ => None,
  };
  // `sys.version_info[0]` or `sys.version_info.major` against a number.
  let major = match left {
    ast::Expr::Subscript(subscript)
      if is_version_info(&subscript.value) && int(&subscript.slice) == Some(0) =>
    {
      true
    }
    ast::Expr::Attribute(attribute)
      if attribute.attr.as_str() == "major" && is_version_info(&attribute.value) =>
    {
      true
    }
    _ => false,
  };
  let (actual, other) = if major {
    (3, int(right)?)
  } else if is_version_info(left) {
    // Against a tuple whose first item is not 3, only the major version decides.
    let ast::Expr::Tuple(tuple) = right else {
      return None;
    };
    let first = int(tuple.elts.first()?)?;
    if first == 3 {
      // `(3,)` comes before every Python 3 version; `(3, 4)` depends on which.
      if tuple.elts.len() != 1 {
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
