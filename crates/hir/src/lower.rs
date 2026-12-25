//! Lowers Ruff's Python AST into [`Module`].

use diagnostics::{Diagnostic, DiagnosticBundle, Ignore, Ranged, Rule, TextRange, TypeIgnores};
use ruff_python_ast::token::TokenKind;
use ruff_python_ast::{self as ast, PySourceType};
use ruff_python_parser::{
  UnsupportedSyntaxErrorKind, parse_unchecked_python2, parse_unchecked_source,
};

use crate::binds::{
  annotation_callees, bound_names, contains_return, contains_yield,
  declarations, imports, names_exposed_by_expr, names_exposed_by_stmt, outer_names,
  outer_names_of_lambda, walrus_targets,
};
use crate::{
  Annotation, AssignTarget, BinaryOp, BoolOp, ClassDef, CompareOp, Comprehension,
  ComprehensionClause, ComprehensionKind, Dataclass, DeleteTarget, FStringPiece, ExceptHandler, Expr, ExprId, FunctionDef,
  ImportAlias,
  DisplayKind, LAMBDA, Module, Param, ParamKind, Spread, Stmt, SuspendKind, UnaryOp, WithItem,
};

/// Parses and lowers `source`. Syntax errors are reported in the bundle; the parser recovers, so
/// a module is always returned.
pub fn lower(source: &str) -> (Module, DiagnosticBundle) {
  lower_in(source, None, false)
}

/// Lowers `source`, a stub file: what a program may do to its module-level names is not worked out, since
/// a stub is not run.
pub fn lower_stub(source: &str) -> (Module, DiagnosticBundle) {
  lower_in(source, None, true)
}

/// Lowers `source`, a module of a package in a Python 2 program: an import that does not say
/// it is relative imports the package's own module when `is_sibling` says it has one by that
/// name, as Python 2 has it (`import helpers` as `from . import helpers`).
pub fn lower_with_siblings(
  source: &str,
  is_sibling: &dyn Fn(&str) -> bool,
) -> (Module, DiagnosticBundle) {
  lower_in(source, Some(is_sibling), false)
}

/// Whether `target` is a name, or a tuple of names and tuples of names.
fn names_only(target: &ast::Expr) -> bool {
  match target {
    ast::Expr::Name(_) => true,
    ast::Expr::Tuple(ast::ExprTuple { elts, .. }) | ast::Expr::List(ast::ExprList { elts, .. }) => {
      elts.iter().all(names_only)
    }
    ast::Expr::Starred(starred) => names_only(&starred.value),
    _ => false,
  }
}

/// Whether the checker models an assignment to `target`: a name, an attribute, an item or slice,
/// or a tuple of such targets, tuples of them nested in it or not (`self.x, self.y`).
fn modelled_target(target: &ast::Expr) -> bool {
  match target {
    ast::Expr::Name(_) | ast::Expr::Attribute(_) | ast::Expr::Subscript(_) => true,
    ast::Expr::Tuple(ast::ExprTuple { elts, .. }) | ast::Expr::List(ast::ExprList { elts, .. }) => {
      elts.iter().all(modelled_target)
    }
    ast::Expr::Starred(starred) => modelled_target(&starred.value),
    _ => false,
  }
}

/// Whether a class body sets `__metaclass__`, which in Python 2 makes the class with it.
fn sets_metaclass(body: &[ast::Stmt]) -> bool {
  body.iter().any(|stmt| match stmt {
    ast::Stmt::Assign(assign) => assign
      .targets
      .iter()
      .any(|target| matches!(target, ast::Expr::Name(name) if name.id.as_str() == "__metaclass__")),
    _ => false,
  })
}

/// Whether a handler of `module` is written `except Error, e:`: two types, the second
/// written as a variable is (`e`, `self.error`, `(a, b)`), not as a class is. Python 2 binds
/// the exception to it; Python 3.14 catches either type (`except ValueError, TypeError:`).
fn catches_into_name(module: &ast::ModModule) -> bool {
  use ruff_python_ast::visitor::{self, Visitor};
  #[derive(Default)]
  struct Finder {
    found: bool,
  }
  impl<'a> Visitor<'a> for Finder {
    fn visit_except_handler(&mut self, handler: &'a ast::ExceptHandler) {
      let ast::ExceptHandler::ExceptHandler(inner) = handler;
      if let Some(ast::Expr::Tuple(tuple)) = inner.type_.as_deref()
        && !tuple.parenthesized
        && let [_, target] = &tuple.elts[..]
      {
        self.found |= match target {
          ast::Expr::Name(name) => name
            .id
            .as_str()
            .chars()
            .next()
            .is_some_and(|first| first.is_lowercase() || first == '_'),
          ast::Expr::Attribute(attribute) => {
            matches!(&*attribute.value, ast::Expr::Name(base) if base.id.as_str() == "self")
          }
          ast::Expr::Tuple(_) | ast::Expr::List(_) => true,
          _ => false,
        };
      }
      visitor::walk_except_handler(self, handler);
    }
  }
  let mut finder = Finder::default();
  finder.visit_body(&module.body);
  finder.found
}

fn lower_in(
  source: &str,
  is_sibling: Option<&dyn Fn(&str) -> bool>,
  stub: bool,
) -> (Module, DiagnosticBundle) {
  let mut parsed = parse_unchecked_source(source, PySourceType::Python);
  // Code that does not parse as Python 3 may be Python 2. So may code with `except Error, e:`,
  // which Python 3.14 reads as catching the tuple `(Error, e)` but legacy code means as
  // `except Error as e:`.
  let mut python2 = false;
  let python2_except = parsed
    .unsupported_syntax_errors()
    .iter()
    .any(|error| error.kind == UnsupportedSyntaxErrorKind::UnparenthesizedExceptionTypes)
    && catches_into_name(parsed.syntax());
  if python2_except || !parsed.errors().is_empty() {
    let as_python2 = parse_unchecked_python2(source);
    let (errors, as_python3) = (as_python2.errors().len(), parsed.errors().len());
    if errors < as_python3 || (python2_except && errors == as_python3) {
      parsed = as_python2;
      python2 = true;
    }
  }

  let mut diagnostics = DiagnosticBundle::default();
  for error in parsed.errors() {
    diagnostics.push(Diagnostic::new(
      Rule::SyntaxError,
      error.error.to_string(),
      error.location,
    ));
  }

  let has_syntax_errors = !parsed.errors().is_empty();
  let comments = || parsed.tokens().iter().filter(|token| token.kind() == TokenKind::Comment);
  let ignores = comments()
    .filter_map(|token| Ignore::parse(&source[token.range()], token.range().start()))
    .collect();
  let code_starts = parsed.syntax().body.first().map(|stmt| stmt.range().start());
  let mut type_ignores = TypeIgnores::default();
  for token in comments() {
    let start = token.range().start();
    type_ignores.add(&source[token.range()], start, code_starts.is_none_or(|code| start < code));
  }
  let mut syntax = parsed.into_syntax();
  if let Some(is_sibling) = is_sibling {
    crate::relative::make_implicit_imports_relative(&mut syntax.body, is_sibling);
  }
  let mut module = Module {
    python2,
    ignores,
    type_ignores,
    ..Module::default()
  };
  let body = &syntax.body;
  // Only a `match` asks.
  if source.contains("case ") {
    module.rebound_builtins = crate::patterns::rebound_builtins(bound_in(body));
    module.declares_outer_names = source.contains("global ") || source.contains("nonlocal ");
  }
  // Lowered statement by statement, to know which of the lowered ones each comes to: what it
  // assigns on objects other than `self` is said of the first.
  let not_on_self = crate::binds::find_assigned_attributes(body, false);
  module.assigned_in_defs = not_on_self.by_def.into_iter().collect();
  for (stmt, names) in body.iter().zip(not_on_self.direct) {
    let first = module.body.len();
    let mut lowered = module.statements(std::slice::from_ref(stmt));
    module.body.append(&mut lowered);
    module
      .assigned_not_on_self_by_statement
      .resize(module.body.len(), Vec::new());
    if first < module.body.len() {
      module.assigned_not_on_self_by_statement[first] = names;
    }
  }
  module.assigned_in_defs.clear();
  module.overloads.clear();

  // Names bound by more than one module-level statement, other than a top-level module that
  // each binds it to by a plain import (`import a.b`, then `import a.c`): that is the same
  // module each time.
  let mut seen: Vec<String> = Vec::new();
  let mut otherwise: Vec<String> = Vec::new();
  for stmt in body {
    for name in crate::binds::bound_names_otherwise(stmt) {
      if !otherwise.contains(&name) {
        otherwise.push(name);
      }
    }
  }
  for stmt in body {
    for name in bound_names(stmt).0 {
      if seen.contains(&name) {
        if let Some((_, last)) = module.last_bound.iter_mut().find(|(bound, _)| *bound == name) {
          *last = stmt.range().end();
        } else if !module.rebound_names.contains(&name) && otherwise.contains(&name) {
          module.last_bound.push((name.clone(), stmt.range().end()));
          module.rebound_names.push(name);
        }
      } else {
        seen.push(name);
      }
    }
  }
  module.bound_names = seen;
  let assigned = crate::binds::find_assigned_attributes(body, true);
  module.assigned_attributes = crate::binds::each_once(assigned.by_statement);
  module.assigned_attributes_not_on_self = crate::binds::each_once(not_on_self.by_statement);
  module.attribute_values_not_on_self = not_on_self.values;
  module.attribute_sites_not_on_self = not_on_self.sites;
  module.assigned_on_self_outside_methods = crate::binds::assigned_on_self_outside_methods(body);
  module.imports = imports(body);
  module.names = crate::names::name_facts(body, python2);
  // What `exec` runs may set those too (`exec(setup)`, `setup` a text the file writes out).
  let set_by_text = match module.names.executes {
    true => crate::binds::attributes_set_in_executed_text(body),
    false => Vec::new(),
  };
  for name in set_by_text {
    if !module.assigned_attributes_not_on_self.contains(&name) {
      module.assigned_attributes_not_on_self.push(name.clone());
    }
    module.attribute_values_not_on_self.push((name.clone(), None));
    module.attribute_sites_not_on_self.push((name.clone(), None));
    if !module.assigned_attributes.contains(&name) {
      module.assigned_attributes.push(name);
    }
  }
  module.has_syntax_errors = has_syntax_errors;
  module.python2 = python2;
  // It runs on Python 2, where the standard library is not what typeshed's stubs describe: what
  // rests on them is not said of it, as of a branch only Python 2 takes.
  if python2 {
    module
      .names
      .py2_only
      .push(TextRange::up_to(diagnostics::TextSize::of(source)));
  }
  // What did not parse may have bound anything (`def f(a, (b, c)):` in Python 2 binds `b` and
  // `c`), and what was recovered around it may read names out of place.
  if module.has_syntax_errors {
    module.names.dynamic = true;
    module.names.names_unseen = true;
    module.names.binds_unseen = true;
    module.names.unresolved.clear();
  }
  module.type_aliases = crate::binds::type_aliases(body);
  module.load_steps = crate::load::load_steps(body);
  if stub {
    return (module, diagnostics);
  }
  let tables = crate::only_read::table_uses(
    body,
    &crate::only_read::Bound {
      module_names: &module.names.module_names,
      rebound: &module.rebound_names,
      in_functions: [&module.rebound_by_functions, &module.nested_bound_names],
    },
  );
  if !module.names.dynamic {
    module.imports_only_read = tables.imports_only_read;
    if !module.names.sets_module_attributes {
      module.only_read = tables.only_read;
    }
  }
  module.modules_as_values = tables.modules_as_values;
  module.mentioned_names = crate::only_read::mentioned_names(body, &module.imports_only_read);
  module.names_in_strings = crate::only_read::names_in_strings(body);
  if !module.names.dynamic && !module.names.sets_module_attributes && !module.has_syntax_errors {
    let unsteady = crate::only_read::unsteady_names(body);
    let mut once: Vec<String> = module
      .names
      .module_names
      .iter()
      .filter(|name| {
        !module.rebound_names.contains(name)
          && !module.rebound_by_functions.contains(name)
          && unsteady.binary_search(name).is_err()
      })
      .cloned()
      .collect();
    once.sort();
    once.dedup();
    module.bound_once = once;
  }
  (module, diagnostics)
}

/// The names the statements of `body` may bind.
fn bound_in(body: &[ast::Stmt]) -> Vec<String> {
  let mut names: Vec<String> = Vec::new();
  for stmt in body {
    for name in bound_names(stmt).0 {
      if !names.contains(&name) {
        names.push(name);
      }
    }
  }
  names
}

fn unsupported(stmt: &ast::Stmt) -> Stmt {
  let exposed = names_exposed_by_stmt(stmt);
  let (binds, mutates) = bound_names(stmt);
  let (globals, nonlocals) = declarations(stmt);
  Stmt::Unsupported {
    span: stmt.range(),
    binds,
    mutates,
    globals,
    nonlocals,
    reads: exposed.reads,
    calls: exposed.calls,
    operands: exposed.operands,
    returns: contains_return(stmt),
  }
}

/// Whether decorator `decorator` is `overload`, by its name or through a module.
fn names_overload(decorator: &ast::Expr) -> bool {
  match decorator {
    ast::Expr::Name(name) => name.id.as_str() == "overload",
    ast::Expr::Attribute(attribute) => attribute.attr.as_str() == "overload",
    _ => false,
  }
}

/// Whether a function body is `...` and nothing else, a docstring aside.
fn is_declaration(body: &[ast::Stmt]) -> bool {
  let mut ellipsis = false;
  for stmt in body {
    match stmt {
      ast::Stmt::Expr(expr) if expr.value.is_ellipsis_literal_expr() => ellipsis = true,
      ast::Stmt::Expr(expr) if expr.value.is_string_literal_expr() => {}
      _ => return false,
    }
  }
  ellipsis
}

/// An unmodelled expression; [`Module::expr`] fills in what it binds.
const UNSUPPORTED: Expr = Expr::Unsupported {
  binds: Vec::new(),
  reads: Vec::new(),
  calls: Vec::new(),
  operands: Vec::new(),
};

fn binary_op(op: ast::Operator) -> Option<BinaryOp> {
  match op {
    ast::Operator::Add => Some(BinaryOp::Add),
    ast::Operator::Sub => Some(BinaryOp::Sub),
    ast::Operator::Mult => Some(BinaryOp::Mul),
    ast::Operator::Div => Some(BinaryOp::Div),
    ast::Operator::Mod => Some(BinaryOp::Mod),
    // None of these changes a builtin value in place: `x //= 2` rebinds `x`.
    ast::Operator::FloorDiv => Some(BinaryOp::FloorDiv),
    ast::Operator::Pow => Some(BinaryOp::Pow),
    ast::Operator::LShift => Some(BinaryOp::LShift),
    ast::Operator::RShift => Some(BinaryOp::RShift),
    ast::Operator::MatMult => Some(BinaryOp::MatMul),
    _ => None,
  }
}

/// [`binary_op`], and those that are only modelled in an expression, not in an augmented
/// assignment (which may change the object in place).
fn expression_op(op: ast::Operator) -> Option<BinaryOp> {
  match op {
    ast::Operator::BitOr => Some(BinaryOp::BitOr),
    ast::Operator::BitAnd => Some(BinaryOp::BitAnd),
    ast::Operator::BitXor => Some(BinaryOp::BitXor),
    op => binary_op(op),
  }
}

/// `name` or `name.attr`, as the names that lead to what is unpacked in a call: read without
/// running code, when it is held as it is.
fn held_path(expr: &ast::Expr) -> Option<Vec<String>> {
  match expr {
    ast::Expr::Name(name) => Some(vec![name.id.as_str().to_string()]),
    ast::Expr::Attribute(attribute) => match &*attribute.value {
      ast::Expr::Name(name) => Some(vec![
        name.id.as_str().to_string(),
        attribute.attr.as_str().to_string(),
      ]),
      _ => None,
    },
    _ => None,
  }
}

fn import_alias(alias: &ast::Alias) -> ImportAlias {
  ImportAlias {
    name: alias.name.as_str().to_string(),
    asname: alias.asname.as_ref().map(|name| name.as_str().to_string()),
  }
}

/// `lhs op rhs`, one comparison.
fn comparison(op: ast::CmpOp, lhs: ExprId, rhs: ExprId) -> Expr {
  let op = match op {
    ast::CmpOp::Eq => CompareOp::Eq,
    ast::CmpOp::NotEq => CompareOp::NotEq,
    ast::CmpOp::Lt => CompareOp::Lt,
    ast::CmpOp::LtE => CompareOp::LtE,
    ast::CmpOp::Gt => CompareOp::Gt,
    ast::CmpOp::GtE => CompareOp::GtE,
    ast::CmpOp::Is => CompareOp::Is,
    ast::CmpOp::IsNot => CompareOp::IsNot,
    ast::CmpOp::In | ast::CmpOp::NotIn => {
      return Expr::Membership {
        negated: op == ast::CmpOp::NotIn,
        element: lhs,
        container: rhs,
      };
    }
  };
  Expr::Compare { op, lhs, rhs }
}

/// Whether `del target` is one the checker models: a name, an attribute, an item or a slice,
/// or a tuple or list of those.
fn deletable(target: &ast::Expr) -> bool {
  match target {
    ast::Expr::Tuple(ast::ExprTuple { elts, .. }) | ast::Expr::List(ast::ExprList { elts, .. }) => {
      elts.iter().all(deletable)
    }
    ast::Expr::Name(_) | ast::Expr::Attribute(_) | ast::Expr::Subscript(_) => true,
    _ => false,
  }
}

fn has_unpacking(elts: &[ast::Expr]) -> bool {
  elts.iter().any(ast::Expr::is_starred_expr)
}

/// Which of the `*args` and `**kwargs` parameters among `parameters` the body (walked by
/// `walk`) uses only to hand on whole, as `*args` and `**kwargs` in a call's arguments: what it
/// hands on is then what it was given. Uses in functions nested in it count too.
fn forwarded(
  parameters: &ast::Parameters,
  walk: impl FnOnce(&mut ForwardUses),
) -> (Option<String>, Option<String>) {
  let star = parameters
    .vararg
    .as_ref()
    .map(|p| p.name.as_str().to_string());
  let double_star = parameters
    .kwarg
    .as_ref()
    .map(|p| p.name.as_str().to_string());
  if star.is_none() && double_star.is_none() {
    return (None, None);
  }
  let mut uses = ForwardUses {
    star: star.clone(),
    double_star: double_star.clone(),
    star_other: false,
    double_star_other: false,
  };
  walk(&mut uses);
  (
    star.filter(|_| !uses.star_other),
    double_star.filter(|_| !uses.double_star_other),
  )
}

/// Finds a use of the `*args` or `**kwargs` parameter other than to hand it on whole.
struct ForwardUses {
  star: Option<String>,
  double_star: Option<String>,
  star_other: bool,
  double_star_other: bool,
}

impl<'a> ast::visitor::Visitor<'a> for ForwardUses {
  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Name(name) => {
        let name = Some(name.id.as_str());
        self.star_other |= self.star.as_deref() == name;
        self.double_star_other |= self.double_star.as_deref() == name;
      }
      ast::Expr::Call(call) => {
        self.visit_expr(&call.func);
        for arg in &call.arguments.args {
          match arg {
            ast::Expr::Starred(starred)
              if matches!(&*starred.value, ast::Expr::Name(name)
                if self.star.as_deref() == Some(name.id.as_str())) => {}
            _ => self.visit_expr(arg),
          }
        }
        for keyword in &call.arguments.keywords {
          match &keyword.value {
            ast::Expr::Name(name)
              if keyword.arg.is_none() && self.double_star.as_deref() == Some(name.id.as_str()) => {
            }
            value => self.visit_expr(value),
          }
        }
      }
      _ => ast::visitor::walk_expr(self, expr),
    }
  }
}

impl Module {
  /// A call. Unpacking (`*items`, `**options`) is modelled when it unpacks a tuple, list or
  /// dict written out, or hands on the `*args` and `**kwargs` of the function it is in (see
  /// [`Expr::ForwardingCall`]); any other is not.
  fn call(&mut self, call: &ast::ExprCall, whole: &ast::Expr) -> Expr {
    let forwardable = self.forwardable.last().cloned().unwrap_or((None, None));
    let (mut star, mut double_star) = (false, false);
    // Unpacking that is neither written out nor handed on: what is passed is not known.
    let mut unknown = false;
    // Nothing passed runs code: a name or a constant, or what is unpacked, read as it is held.
    let simple = |expr: &ast::Expr| {
      matches!(
        expr,
        ast::Expr::Name(_)
          | ast::Expr::StringLiteral(_)
          | ast::Expr::NumberLiteral(_)
          | ast::Expr::BooleanLiteral(_)
          | ast::Expr::NoneLiteral(_)
      )
    };
    let all_simple = call.arguments.args.iter().all(|arg| match arg {
      ast::Expr::Starred(starred) => held_path(&starred.value).is_some(),
      arg => simple(arg),
    }) && call
      .arguments
      .keywords
      .iter()
      .all(|keyword| match keyword.arg {
        None => held_path(&keyword.value).is_some(),
        Some(_) => simple(&keyword.value),
      });
    // `*name`, the last positional argument: handed on if it holds a tuple.
    let mut sequence: Option<Vec<String>> = None;
    if all_simple
      && let Some(ast::Expr::Starred(starred)) = call.arguments.args.last()
      && let Some(path) = held_path(&starred.value)
      && !(path.len() == 1 && forwardable.0.as_deref() == Some(path[0].as_str()))
      // A generator held in the name until here is gone through as the name is read.
      && !self.held_generators.values().any(|read| *read == starred.value.range())
      && call.arguments.args[..call.arguments.args.len() - 1]
        .iter()
        .all(|arg| !arg.is_starred_expr())
    {
      // The attribute as Python stores it, private names mangled as where it is read.
      sequence = Some(self.mangled_path(path));
    }
    let last_arg = call.arguments.args.len().checked_sub(1);
    // What is unpacked, checked before anything is lowered.
    for (index, arg) in call.arguments.args.iter().enumerate() {
      match arg {
        ast::Expr::Starred(_) if sequence.is_some() && Some(index) == last_arg => {}
        ast::Expr::Starred(starred) => match &*starred.value {
          ast::Expr::Tuple(ast::ExprTuple { elts, .. })
          | ast::Expr::List(ast::ExprList { elts, .. })
            if !star && !has_unpacking(elts) => {}
          ast::Expr::Name(name) if !star && forwardable.0.as_deref() == Some(name.id.as_str()) => {
            star = true;
          }
          _ => unknown = true,
        },
        // What is handed on comes after what is written out.
        _ if star => unknown = true,
        _ => {}
      }
    }
    let mut names: Vec<&str> = Vec::new();
    // `**name`, last, where nothing else passed runs code: handed on if it holds known keys.
    // After `*args` handed on, too: `super().__init__(name, *args, **kwargs)` where the
    // function takes something out of `kwargs` first.
    let mut mapping: Option<Vec<String>> = None;
    let last_keyword = call.arguments.keywords.len().checked_sub(1);
    if !unknown
      && all_simple
      && let Some((last, rest)) = call.arguments.keywords.split_last()
      && last.arg.is_none()
      && let Some(path) = held_path(&last.value)
      && !(path.len() == 1 && forwardable.1.as_deref() == Some(path[0].as_str()))
      && rest.iter().all(|keyword| keyword.arg.is_some())
    {
      // The attribute as Python stores it, private names mangled as where it is read.
      mapping = Some(self.mangled_path(path));
    }
    for (index, keyword) in call.arguments.keywords.iter().enumerate() {
      match (&keyword.arg, &keyword.value) {
        (None, _) if mapping.is_some() && Some(index) == last_keyword => {}
        (Some(name), _) => names.push(name.as_str()),
        (None, ast::Expr::Dict(dict)) => {
          for item in &dict.items {
            match &item.key {
              Some(ast::Expr::StringLiteral(key)) => names.push(key.value.to_str()),
              _ => unknown = true,
            }
          }
        }
        (None, ast::Expr::Name(name))
          if !double_star && forwardable.1.as_deref() == Some(name.id.as_str()) =>
        {
          double_star = true;
        }
        _ => unknown = true,
      }
    }
    // A name given twice makes the call fail: not modelled.
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() != names.len() {
      return UNSUPPORTED;
    }
    let callee = self.expr(&call.func);
    if unknown {
      let mut values = Vec::new();
      let mut spread = Spread::default();
      for arg in &call.arguments.args {
        let (value, starred) = match arg {
          ast::Expr::Starred(starred) => (self.expr(&starred.value), true),
          _ => (self.expr(arg), false),
        };
        values.push(value);
        if starred || !spread.rest.is_empty() {
          spread.rest.push((value, starred));
        } else {
          spread.args.push(value);
        }
      }
      for keyword in &call.arguments.keywords {
        let value = self.expr(&keyword.value);
        values.push(value);
        match &keyword.arg {
          Some(name) => spread.keywords.push((name.as_str().to_string(), value)),
          None => spread.mappings.push((spread.keywords.len(), value)),
        }
      }
      return Expr::UnpackingCall {
        callee,
        values,
        spread,
        forwarded: false,
      };
    }
    let mut args = Vec::new();
    let mut handed = Vec::new();
    // The call as written, for when what is handed on is not known: what is written out
    // still fails the same way whatever that is (6.3.4).
    let mut spread = Spread::default();
    let positional = |spread: &mut Spread, value: ExprId, starred: bool| {
      if starred || !spread.rest.is_empty() {
        spread.rest.push((value, starred));
      } else {
        spread.args.push(value);
      }
    };
    for arg in &call.arguments.args {
      match arg {
        ast::Expr::Starred(starred) => match &*starred.value {
          ast::Expr::Tuple(ast::ExprTuple { elts, .. })
          | ast::Expr::List(ast::ExprList { elts, .. }) => {
            for elt in elts {
              let value = self.expr(elt);
              args.push(value);
              positional(&mut spread, value, false);
            }
          }
          // What the function was given, handed on.
          value => {
            let value = self.expr(value);
            handed.push(value);
            positional(&mut spread, value, true);
          }
        },
        _ => {
          let value = self.expr(arg);
          args.push(value);
          positional(&mut spread, value, false);
        }
      }
    }
    let mut keywords = Vec::new();
    for keyword in &call.arguments.keywords {
      match (&keyword.arg, &keyword.value) {
        (Some(name), value) => keywords.push((name.as_str().to_string(), self.expr(value))),
        (None, ast::Expr::Dict(dict)) => {
          for item in &dict.items {
            if let Some(ast::Expr::StringLiteral(key)) = &item.key {
              keywords.push((key.value.to_str().to_string(), self.expr(&item.value)));
            }
          }
        }
        // In the fallback, a value like any other.
        (None, value) => {
          let value = self.expr(value);
          handed.push(value);
          spread.mappings.push((keywords.len(), value));
        }
      }
    }
    spread.keywords.clone_from(&keywords);
    // Without what is handed on, the call is that, written out.
    let mut values: Vec<ExprId> = args.clone();
    values.extend(keywords.iter().map(|(_, value)| *value));
    values.extend(handed);
    let lowered = Expr::Call {
      callee,
      args,
      keywords,
    };
    if !star && !double_star && sequence.is_none() && mapping.is_none() {
      return lowered;
    }
    let call_id = self.alloc(lowered, whole.range());
    // Taken when what is handed on is not known: laid out as nothing known, so that it is
    // the call made with arguments not known.
    let fallback = self.alloc(
      Expr::UnpackingCall {
        callee,
        values,
        spread,
        forwarded: true,
      },
      whole.range(),
    );
    Expr::ForwardingCall {
      call: call_id,
      star,
      double_star,
      sequence,
      mapping,
      fallback,
    }
  }

  /// The expressions of an f-string's `{...}`, in the order they are evaluated: the value,
  /// then any written in its format spec (`{x:>{width}}`).
  fn interpolation(&mut self, element: &ast::InterpolatedElement, parts: &mut Vec<ExprId>) {
    parts.push(self.expr(&element.expression));
    if let Some(spec) = &element.format_spec {
      for inner in spec.elements.interpolations() {
        self.interpolation(inner, parts);
      }
    }
  }

  pub(crate) fn alloc(&mut self, expr: Expr, span: TextRange) -> ExprId {
    self.spans.push(span);
    self.exprs.alloc(expr)
  }

  /// A path `held_path` gave, with its attribute as Python stores it (see [`Self::mangle`]).
  fn mangled_path(&self, mut path: Vec<String>) -> Vec<String> {
    if let Some(attr) = path.get_mut(1) {
      *attr = self.mangle(attr);
    }
    path
  }

  /// The attribute name as Python stores it: inside a class body, `__name` (without trailing
  /// underscores) becomes `_Class__name`, private to that class.
  fn mangle(&self, attr: &str) -> String {
    let class = self
      .class_stack
      .last()
      .map(|class| class.trim_start_matches('_'));
    match class {
      Some(class) if attr.starts_with("__") && !attr.ends_with("__") && !class.is_empty() => {
        format!("_{class}{attr}")
      }
      _ => attr.to_string(),
    }
  }

  /// A name bound or read where it is written: mangled in a class body itself, where `__x`
  /// is stored as `_Class__x`.
  pub(crate) fn name(&self, name: &str) -> String {
    if self.in_class_body {
      self.mangle(name)
    } else {
      name.to_string()
    }
  }

  /// Lowers what runs in a scope of its own: a function's body is not the class's.
  fn in_function<T>(&mut self, lower: impl FnOnce(&mut Self) -> T) -> T {
    let outer = std::mem::replace(&mut self.in_class_body, false);
    let lowered = lower(self);
    self.in_class_body = outer;
    lowered
  }

  /// Notes the function `stmt` is an `@overload` of, if it is one.
  fn note_overload(&mut self, stmt: &ast::Stmt) {
    if let ast::Stmt::FunctionDef(def) = stmt
      && def.decorator_list.iter().any(|decorator| names_overload(&decorator.expression))
    {
      self.overloads.insert(def.name.to_string());
    }
  }

  pub(crate) fn block(&mut self, stmts: &[ast::Stmt]) -> Vec<Stmt> {
    let overloads = std::mem::take(&mut self.overloads);
    let lowered = self.statements(stmts);
    self.overloads = overloads;
    lowered
  }

  /// Lowers statements of the block being lowered.
  fn statements(&mut self, stmts: &[ast::Stmt]) -> Vec<Stmt> {
    let mut lowered = Vec::new();
    for stmt in stmts {
      let outer = std::mem::take(&mut self.after);
      lowered.push(self.stmt(stmt));
      lowered.append(&mut self.after);
      self.after = outer;
      self.note_overload(stmt);
    }
    lowered
  }

  /// A name no name of the program's can be: Python cannot write it.
  /// `expr`, part of an augmented assignment's target, evaluated once: itself where it is a
  /// name or a constant, which may be evaluated again; else a temporary it is assigned to in
  /// `first`, the first time it is asked for (the same expression, by its range, after that).
  fn evaluated_once(&mut self, expr: &ast::Expr, first: &mut Vec<(TextRange, String, Stmt)>) -> ExprId {
    let plain = matches!(
      expr,
      ast::Expr::Name(_)
        | ast::Expr::StringLiteral(_)
        | ast::Expr::NumberLiteral(_)
        | ast::Expr::BooleanLiteral(_)
        | ast::Expr::NoneLiteral(_)
    );
    if plain {
      return self.expr(expr);
    }
    let range = expr.range();
    // The same bounds, each evaluated once, make a `slice` equal to it.
    if let ast::Expr::Slice(slice) = expr {
      let [start, stop, step] =
        [&slice.lower, &slice.upper, &slice.step].map(|bound| bound.as_deref().map(|bound| self.evaluated_once(bound, first)));
      return self.alloc(Expr::SliceObject { start, stop, step }, range);
    }
    let held = first
      .iter()
      .find(|(at, _, _)| *at == range)
      .map(|(_, temporary, _)| temporary.clone());
    let temporary = match held {
      Some(temporary) => temporary,
      None => {
        let temporary = self.temporary();
        let value = self.expr(expr);
        let assign = Stmt::Assign {
          target: AssignTarget::Name(temporary.clone()),
          value,
          augmented: false,
          annotation: None,
        };
        first.push((range, temporary.clone(), assign));
        temporary
      }
    };
    self.alloc(Expr::Name(temporary), range)
  }

  pub(crate) fn temporary(&mut self) -> String {
    let temporary = format!(".{}", self.temporaries);
    self.temporaries += 1;
    temporary
  }

  /// A tuple target with tuples nested in it, of names only (`i, (key, value)`): the flat
  /// tuple target with a temporary in place of each nested one, and the nested ones, each with
  /// its temporary. A temporary's name cannot be written in Python, so it is no name of the
  /// program's.
  ///
  /// With `leaves`, the target may also hold attributes and items (`self.x, self.y`, nested or
  /// not). Python assigns those left to right, each evaluating its object (and index) just
  /// before it is set, so from the first element that is not a name on, every element is
  /// unpacked into a temporary and then assigned from it in order: `self.x, self.y = x, y` is
  /// `t1, t2 = x, y` then `self.x = t1` and `self.y = t2`, and `a[i], i = v` reads `i` before
  /// it is rebound.
  ///
  /// `None` for any other target.
  fn unpacking<'t>(
    &mut self,
    target: &'t ast::Expr,
    leaves: bool,
  ) -> Option<(AssignTarget, Vec<(String, &'t ast::Expr)>)> {
    let elts = match target {
      ast::Expr::Tuple(ast::ExprTuple { elts, .. })
      | ast::Expr::List(ast::ExprList { elts, .. }) => elts,
      _ => return None,
    };
    let ordered = !elts.iter().all(names_only);
    if ordered && !(leaves && elts.iter().all(modelled_target)) {
      return None;
    }
    let mut names = Vec::new();
    let mut nested = Vec::new();
    let mut starred = None;
    for (index, elt) in elts.iter().enumerate() {
      let elt = match elt {
        ast::Expr::Starred(star) => {
          starred = Some(index);
          &*star.value
        }
        elt => elt,
      };
      match elt {
        ast::Expr::Name(name) if nested.is_empty() || !ordered => {
          names.push(self.name(name.id.as_str()));
        }
        _ => {
          let temporary = self.temporary();
          names.push(temporary.clone());
          nested.push((temporary, elt));
        }
      }
    }
    let span = target.range();
    Some((AssignTarget::Tuple { names, starred, span }, nested))
  }

  /// Each temporary of [`Self::unpacking`] assigned to the target it stands for, as
  /// `(target, value)` pairs in the order Python assigns them: a nested tuple is unpacked, and
  /// what is nested in it assigned, before the targets after it.
  fn unpack_nested(&mut self, nested: Vec<(String, &ast::Expr)>) -> Vec<(AssignTarget, ExprId)> {
    let mut pairs = Vec::new();
    for (temporary, target) in nested {
      let value = self.alloc(Expr::Name(temporary), target.range());
      match self.unpacking(target, true) {
        Some((flat, inner)) => {
          pairs.push((flat, value));
          pairs.extend(self.unpack_nested(inner));
        }
        None => {
          let single = self
            .target(target)
            .expect("an element of an unpacking is a target or an unpacking");
          pairs.push((single, value));
        }
      }
    }
    pairs
  }

  /// Statements assigning what [`Self::unpack_nested`] gives.
  fn unpack_statements(&mut self, nested: Vec<(String, &ast::Expr)>) -> Vec<Stmt> {
    self
      .unpack_nested(nested)
      .into_iter()
      .map(|(target, value)| Stmt::Assign {
        target,
        value,
        augmented: false,
        annotation: None,
      })
      .collect()
  }

  fn exprs(&mut self, exprs: &[ast::Expr]) -> Vec<ExprId> {
    exprs.iter().map(|expr| self.expr(expr)).collect()
  }

  /// A target the checker can assign to, or `None` if its shape is not modelled.
  fn target(&mut self, target: &ast::Expr) -> Option<AssignTarget> {
    match target {
      ast::Expr::Name(name) => Some(AssignTarget::Name(self.name(name.id.as_str()))),
      ast::Expr::Attribute(attribute) => Some(AssignTarget::Attribute {
        object: self.expr(&attribute.value),
        attr: self.mangle(attribute.attr.as_str()),
      }),
      ast::Expr::Subscript(subscript) => {
        Some(AssignTarget::Subscript {
          object: self.expr(&subscript.value),
          index: self.expr(&subscript.slice),
        })
      }
      ast::Expr::Tuple(tuple) => tuple
        .elts
        .iter()
        .map(|elt| match elt {
          ast::Expr::Name(name) => Some(self.name(name.id.as_str())),
          _ => None,
        })
        .collect::<Option<Vec<String>>>()
        .map(|names| AssignTarget::Tuple {
          names,
          starred: None,
          span: tuple.range(),
        }),
      _ => None,
    }
  }

  /// Each decorator as the call it makes: `@d` above the definition of `name` is `name = d(name)`
  /// once the name is bound.
  fn decorators(&mut self, decorators: &[ast::Decorator], name: &ast::Identifier) -> Vec<ExprId> {
    decorators
      .iter()
      .map(|decorator| {
        let callee = self.expr(&decorator.expression);
        let defined = self.alloc(Expr::Name(self.name(name.as_str())), name.range());
        let call = Expr::Call {
          callee,
          args: vec![defined],
          keywords: Vec::new(),
        };
        self.alloc(call, decorator.range())
      })
      .collect()
  }

  /// The named parameters: positional-only, then regular, then keyword-only.
  fn params(&mut self, parameters: &ast::Parameters) -> Vec<Param> {
    let kinds = [
      (&parameters.posonlyargs, ParamKind::PositionalOnly),
      (&parameters.args, ParamKind::Regular),
      (&parameters.kwonlyargs, ParamKind::KeywordOnly),
    ];
    kinds
      .into_iter()
      .flat_map(|(params, kind)| params.iter().map(move |param| (param, kind)))
      .map(|(param, kind)| Param {
        name: param.name().as_str().to_string(),
        span: param.range(),
        has_default: param.default.is_some(),
        default: param.default.as_deref().map(|default| self.expr(default)),
        kind,
        annotation: param.annotation().map(Annotation::of),
      })
      .collect()
  }

  /// A comprehension, or `None` if it has a clause that is not modelled (a target that is not
  /// a name or a flat tuple of names). An `async for` clause goes through what `__aiter__` and
  /// `__anext__` give, which is not known: its iterable is handed to code not followed.
  fn comprehension(
    &mut self,
    kind: ComprehensionKind,
    element: &ast::Expr,
    value: Option<&ast::Expr>,
    generators: &[ast::Comprehension],
  ) -> Option<Expr> {
    let mut clauses = Vec::new();
    for generator in generators {
      // Each iterable is evaluated before the names its own clause binds.
      let mut iter = self.expr(&generator.iter);
      if generator.is_async {
        let span = self.span(iter);
        iter = self.alloc(
          Expr::Opaque {
            parts: vec![iter],
            gives_str: false,
          },
          span,
        );
      }
      let (target, nested) = match self.target(&generator.target) {
        Some(target @ (AssignTarget::Name(_) | AssignTarget::Tuple { .. })) => (target, Vec::new()),
        Some(_) => return None,
        None => self.unpacking(&generator.target, false)?,
      };
      // `for i, (key, value) in ...` is `for i, t in ...` then `for key, value in [t]`, with
      // the conditions last.
      let mut each = vec![(target, iter)];
      for (target, value) in self.unpack_nested(nested) {
        let range = self.span(value);
        let single = self.alloc(Expr::List(vec![value]), range);
        each.push((target, single));
      }
      let conditions = self.exprs(&generator.ifs);
      let last = each.len() - 1;
      for (index, (target, iter)) in each.into_iter().enumerate() {
        clauses.push(ComprehensionClause {
          target,
          iter,
          conditions: if index == last {
            conditions.clone()
          } else {
            Vec::new()
          },
        });
      }
    }
    Some(Expr::Comprehension(Box::new(Comprehension {
      kind,
      // In Python 2 a list comprehension's variables are those of the scope it is in.
      leaks: self.python2 && kind == ComprehensionKind::List,
      element: self.expr(element),
      value: value.map(|value| self.expr(value)),
      clauses,
      held_until: None,
    })))
  }

  fn stmt(&mut self, stmt: &ast::Stmt) -> Stmt {
    match stmt {
      ast::Stmt::FunctionDef(def) => self.function_def(def),
      ast::Stmt::ClassDef(def) => self.class_def(def),
      ast::Stmt::Assign(assign) if assign.targets.len() > 1 => self.assign_each(assign, stmt),
      ast::Stmt::Assign(assign) if assign.targets.len() == 1 => {
        let Some(target) = self.target(&assign.targets[0]) else {
          // `a, (b, c) = x` is `a, t = x` then `b, c = t`.
          let Some((target, nested)) = self.unpacking(&assign.targets[0], true) else {
            return unsupported(stmt);
          };
          let value = self.expr(&assign.value);
          let unpacked = self.unpack_statements(nested);
          self.after.extend(unpacked);
          return Stmt::Assign {
            target,
            value,
            augmented: false,
            annotation: None,
          };
        };
        Stmt::Assign {
          target,
          value: self.expr(&assign.value),
          augmented: false,
          annotation: None,
        }
      }
      // `x: int = 1`. A bare `x: int` binds nothing.
      ast::Stmt::AnnAssign(assign) => {
        let Some(target) = self.target(&assign.target) else {
          return unsupported(stmt);
        };
        let Some(value) = &assign.value else {
          return Stmt::Declare {
            target,
            annotation: Annotation::of(&assign.annotation),
          };
        };
        Stmt::Assign {
          target,
          value: self.expr(value),
          augmented: false,
          annotation: Some(Annotation::of(&assign.annotation)),
        }
      }
      ast::Stmt::AugAssign(assign) => self.aug_assign(assign, stmt),
      ast::Stmt::Return(ret) => Stmt::Return {
        value: ret.value.as_deref().map(|value| self.expr(value)),
      },
      ast::Stmt::Try(try_stmt) if !try_stmt.is_star => Stmt::Try {
        binds: bound_in(&try_stmt.body),
        body: self.block(&try_stmt.body),
        handlers: try_stmt
          .handlers
          .iter()
          .map(|ast::ExceptHandler::ExceptHandler(handler)| ExceptHandler {
            exception: handler.type_.as_deref().map(|caught| self.expr(caught)),
            name: handler.name.as_ref().map(|name| name.as_str().to_string()),
            body: self.block(&handler.body),
          })
          .collect(),
        orelse: self.block(&try_stmt.orelse),
        finalbody: self.block(&try_stmt.finalbody),
      },
      ast::Stmt::With(with) => self.with(with, stmt),
      ast::Stmt::If(stmt) => self.if_chain(stmt),
      ast::Stmt::While(while_stmt) => Stmt::While {
        test: self.expr(&while_stmt.test),
        body: self.block(&while_stmt.body),
        orelse: self.block(&while_stmt.orelse),
      },
      ast::Stmt::For(for_stmt) => self.for_loop(for_stmt, stmt),
      ast::Stmt::Raise(stmt) => Stmt::Raise {
        value: stmt.exc.as_deref().map(|value| self.expr(value)),
        asserted: false,
      },
      // `assert False`, `assert 0, "why"`: it always raises (unless Python runs with `-O`,
      // which code that writes it does not count on).
      ast::Stmt::Assert(assert)
        if matches!(
          &*assert.test,
          ast::Expr::BooleanLiteral(ast::ExprBooleanLiteral { value: false, .. })
        ) || matches!(&*assert.test, ast::Expr::NumberLiteral(number)
          if matches!(&number.value, ast::Number::Int(int) if *int == 0)) =>
      {
        Stmt::Raise {
          value: assert.msg.as_deref().map(|value| self.expr(value)),
          asserted: true,
        }
      }
      // `assert test, msg` is `if test: pass` / `else: raise msg`, so code after it sees the
      // test hold, as Python runs it without `-O`.
      ast::Stmt::Assert(assert) => {
        let test = self.expr(&assert.test);
        let value = assert.msg.as_deref().map(|value| self.expr(value));
        Stmt::If {
          test,
          body: vec![Stmt::Pass],
          orelse: vec![Stmt::Raise { value, asserted: true }],
        }
      }
      ast::Stmt::Break(_) => Stmt::Break,
      ast::Stmt::Continue(_) => Stmt::Continue,
      ast::Stmt::Pass(_) => Stmt::Pass,
      ast::Stmt::Import(import) => Stmt::Import(import.names.iter().map(import_alias).collect()),
      ast::Stmt::ImportFrom(import) => Stmt::ImportFrom {
        level: import.level,
        module: import.module.as_ref().map(|m| m.as_str().to_string()),
        names: import.names.iter().map(import_alias).collect(),
      },
      ast::Stmt::Global(global) => Stmt::Global(
        global
          .names
          .iter()
          .map(|n| n.as_str().to_string())
          .collect(),
      ),
      ast::Stmt::Nonlocal(nonlocal) => Stmt::Nonlocal(
        nonlocal
          .names
          .iter()
          .map(|n| n.as_str().to_string())
          .collect(),
      ),
      ast::Stmt::Expr(expr) => Stmt::Expr(self.expr(&expr.value)),
      ast::Stmt::Delete(delete) if delete.targets.iter().all(deletable) => {
        let mut targets = Vec::new();
        for target in &delete.targets {
          self.delete_targets(target, &mut targets);
        }
        Stmt::Delete(targets)
      }
      ast::Stmt::Match(matched) => self.match_statement(matched).unwrap_or_else(|| unsupported(stmt)),
      _ => unsupported(stmt),
    }
  }

  /// A `def`, with what is found of its body before any of it is run.
  fn function_def(&mut self, def: &ast::StmtFunctionDef) -> Stmt {
    let parameters = &def.parameters;
    let (free_names, rebinds) = outer_names(def);
    // And the names the body itself binds more than once: a function nested in it
    // may find another value under the name than the one there when it was defined.
    let mut seen: Vec<String> = Vec::new();
    let mut again: Vec<String> = Vec::new();
    for stmt in &def.body {
      for name in bound_names(stmt).0 {
        if seen.contains(&name) {
          again.push(name);
        } else {
          seen.push(name);
        }
      }
    }
    for name in &seen {
      if !self.nested_bound_names.contains(name) {
        self.nested_bound_names.push(name.clone());
      }
    }
    for name in &rebinds {
      if !self.rebound_by_functions.contains(name) {
        self.rebound_by_functions.push(name.clone());
      }
    }
    for name in rebinds.iter().chain(&again) {
      if !self.rebound_names.contains(name) {
        self.rebound_names.push(name.clone());
      }
    }
    let enclosed = self.enclosed(&free_names);
    let locals = crate::binds::local_names(def, self.python2);
    let annotation_callees = annotation_callees(def)
      .into_iter()
      .map(|callee| self.expr(callee))
      .collect();
    self.defines_coroutines |= def.is_async;
    let decorators = self.decorators(&def.decorator_list, &def.name);
    let params = self.params(parameters);
    Stmt::FunctionDef(FunctionDef {
      name: self.name(def.name.as_str()),
      name_span: def.name.range(),
      params,
      has_varargs: parameters.vararg.is_some(),
      has_kwargs: parameters.kwarg.is_some(),
      vararg: parameters
        .vararg
        .as_ref()
        .map(|p| p.name.as_str().to_string()),
      kwarg: parameters
        .kwarg
        .as_ref()
        .map(|p| p.name.as_str().to_string()),
      is_decorated: !def.decorator_list.is_empty(),
      decorators,
      is_deferred: def.is_async || contains_yield(&def.body),
      is_generator: !def.is_async && contains_yield(&def.body),
      is_coroutine: def.is_async && !contains_yield(&def.body),
      free_names,
      enclosed,
      rebinds,
      writes_through_sys_modules: crate::binds::writes_through_sys_modules(&def.body, true),
      locals: locals.clone(),
      annotation_callees,
      returns: def.returns.as_deref().map(Annotation::of),
      is_overloaded: self.overloads.contains(def.name.as_str()),
      on_first: Box::new(crate::binds::first_param_use(def)),
      fills_a_param: crate::binds::fills_a_param(def),
      assigned_not_on_self: self
        .assigned_in_defs
        .get(&def.name.range().start())
        .cloned()
        .unwrap_or_default(),
      has_return: def.body.iter().any(contains_return),
      is_declaration: is_declaration(&def.body),
      body: {
        self.forwardable.push(forwarded(parameters, |visitor| {
          ast::visitor::Visitor::visit_body(visitor, &def.body);
        }));
        let held = crate::held::held_generators(&def.body);
        let outer = std::mem::replace(&mut self.held_generators, held);
        self.enclosing_locals.push(locals);
        let body = self.in_function(|this| this.block(&def.body));
        self.enclosing_locals.pop();
        self.held_generators = outer;
        self.forwardable.pop();
        body
      },
    })
  }

  /// Those of `free_names`, which a function being lowered reads, that a function around it binds.
  fn enclosed(&self, free_names: &[String]) -> Vec<String> {
    let bound = |name: &&String| self.enclosing_locals.iter().any(|locals| locals.binary_search(name).is_ok());
    free_names.iter().filter(bound).cloned().collect()
  }

  /// A `class`.
  fn class_def(&mut self, def: &ast::StmtClassDef) -> Stmt {
    let bases = match &def.arguments {
      Some(arguments) if !has_unpacking(&arguments.args) => self.exprs(&arguments.args),
      _ => Vec::new(),
    };
    let keywords = match &def.arguments {
      Some(arguments) => arguments
        .keywords
        .iter()
        .map(|keyword| self.expr(&keyword.value))
        .collect(),
      None => Vec::new(),
    };
    for stmt in &def.body {
      for name in bound_names(stmt).0 {
        if !self.nested_bound_names.contains(&name) {
          self.nested_bound_names.push(name);
        }
      }
    }
    let decorators = self.decorators(&def.decorator_list, &def.name);
    let name = self.name(def.name.as_str());
    self.class_stack.push(def.name.as_str().to_string());
    let outer = std::mem::replace(&mut self.in_class_body, true);
    self.forwardable.push((None, None));
    let body = self.block(&def.body);
    // Lowered as a method of the class would be.
    let dataclass = crate::dataclass::made(def).map(|made| Dataclass {
      init: made.init.and_then(|init| match self.stmt(&ast::Stmt::FunctionDef(init)) {
        Stmt::FunctionDef(init) => Some(Box::new(init)),
        _ => None,
      }),
      class_values: made
        .class_values
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.map(|value| self.expr(value))))
        .collect(),
      match_args: made.match_args,
    });
    self.forwardable.pop();
    self.in_class_body = outer;
    self.class_stack.pop();
    Stmt::ClassDef(ClassDef {
      name,
      name_span: def.name.range(),
      bases,
      locals: crate::binds::class_local_names(def, self.python2),
      plain_values: crate::binds::plain_values(def),
      slots: crate::binds::slots(&def.body).unwrap_or_default(),
      strings: crate::binds::string_literals(&def.body),
      slots_unknown: crate::binds::slots(&def.body).is_none(),
      has_unknown_bases: def.arguments.as_ref().is_some_and(|arguments| {
        !arguments.keywords.is_empty() || has_unpacking(&arguments.args)
      }) || sets_metaclass(&def.body),
      metaclass_only: def.arguments.as_ref().is_none_or(|arguments| {
        !has_unpacking(&arguments.args)
          && arguments.keywords.iter().all(|keyword| {
            keyword
              .arg
              .as_ref()
              .is_some_and(|arg| arg.as_str() == "metaclass")
          })
      }),
      keywords,
      is_decorated: !def.decorator_list.is_empty(),
      decorators,
      dataclass,
      body,
    })
  }

  /// `a = b = v` is `t = v`, then `a = t` and `b = t`, left to right as Python assigns.
  fn assign_each(&mut self, assign: &ast::StmtAssign, stmt: &ast::Stmt) -> Stmt {
    if !assign.targets.iter().all(modelled_target) {
      return unsupported(stmt);
    }
    let temporary = self.temporary();
    let value = self.expr(&assign.value);
    for target in &assign.targets {
      let value = self.alloc(Expr::Name(temporary.clone()), assign.value.range());
      let (target, nested) = match self.target(target) {
        Some(target) => (target, Vec::new()),
        None => self
          .unpacking(target, true)
          .expect("a modelled target is a target or an unpacking"),
      };
      self.after.push(Stmt::Assign {
        target,
        value,
        augmented: false,
        annotation: None,
      });
      let unpacked = self.unpack_statements(nested);
      self.after.extend(unpacked);
    }
    Stmt::Assign {
      target: AssignTarget::Name(temporary),
      value,
      augmented: false,
      annotation: None,
    }
  }

  /// `x += 1` is `x = x + 1`, marked augmented: the checker calls the in-place method where there is
  /// one (7.2.1). The target's object and index are evaluated once, into temporaries first where
  /// they are more than a name or a constant.
  fn aug_assign(&mut self, assign: &ast::StmtAugAssign, stmt: &ast::Stmt) -> Stmt {
    let Some(op) = expression_op(assign.op) else {
      return unsupported(stmt);
    };
    let mut first = Vec::new();
    let (target, lhs) = match &*assign.target {
      ast::Expr::Name(name) => {
        let name = self.name(name.id.as_str());
        let read = self.alloc(Expr::Name(name.clone()), assign.target.range());
        (AssignTarget::Name(name), read)
      }
      ast::Expr::Attribute(attribute) => {
        let attr = self.mangle(attribute.attr.as_str());
        let object = self.evaluated_once(&attribute.value, &mut first);
        let read_object = self.evaluated_once(&attribute.value, &mut first);
        let read = Expr::Attribute {
          object: read_object,
          attr: attr.clone(),
        };
        let read = self.alloc(read, assign.target.range());
        (AssignTarget::Attribute { object, attr }, read)
      }
      ast::Expr::Subscript(subscript) => {
        let object = self.evaluated_once(&subscript.value, &mut first);
        let index = self.evaluated_once(&subscript.slice, &mut first);
        let read_object = self.evaluated_once(&subscript.value, &mut first);
        let read_index = self.evaluated_once(&subscript.slice, &mut first);
        let read = Expr::Subscript {
          object: read_object,
          index: read_index,
        };
        let read = self.alloc(read, assign.target.range());
        (AssignTarget::Subscript { object, index }, read)
      }
      _ => return unsupported(stmt),
    };
    let rhs = self.expr(&assign.value);
    let augmented = Stmt::Assign {
      target,
      value: self.alloc(Expr::Binary { op, lhs, rhs }, assign.range()),
      augmented: true,
      annotation: None,
    };
    if first.is_empty() {
      return augmented;
    }
    let mut statements = first.into_iter().map(|(_, _, stmt)| stmt);
    let head = statements.next().expect("not empty");
    let mut rest: Vec<Stmt> = statements.collect();
    rest.push(augmented);
    rest.append(&mut self.after);
    self.after = rest;
    head
  }

  /// A `with`.
  fn with(&mut self, with: &ast::StmtWith, stmt: &ast::Stmt) -> Stmt {
    let mut items = Vec::new();
    for item in &with.items {
      let target = match item.optional_vars.as_deref() {
        Some(target) => match self.target(target) {
          Some(target) => Some(target),
          None => return unsupported(stmt),
        },
        None => None,
      };
      items.push(WithItem {
        context: self.expr(&item.context_expr),
        target,
      });
    }
    Stmt::With {
      is_async: with.is_async,
      items,
      binds: bound_in(&with.body),
      body: self.block(&with.body),
    }
  }

  /// An `if`, each `elif` in the `else` of the one before it.
  fn if_chain(&mut self, stmt: &ast::StmtIf) -> Stmt {
    let test = self.expr(&stmt.test);
    let body = self.block(&stmt.body);
    // Build the `elif` chain from the innermost clause outwards.
    let mut orelse = Vec::new();
    let mut clauses: Vec<(Option<ExprId>, Vec<Stmt>)> = stmt
      .elif_else_clauses
      .iter()
      .map(|clause| {
        let test = clause.test.as_ref().map(|test| self.expr(test));
        (test, self.block(&clause.body))
      })
      .collect();
    while let Some((clause_test, clause_body)) = clauses.pop() {
      orelse = match clause_test {
        Some(test) => vec![Stmt::If {
          test,
          body: clause_body,
          orelse,
        }],
        None => clause_body,
      };
    }
    Stmt::If { test, body, orelse }
  }

  /// `async for`: as `for`, over what `__aiter__` and `__anext__` give, which is not known: the
  /// iterable is handed to code not followed.
  fn for_loop(&mut self, for_stmt: &ast::StmtFor, stmt: &ast::Stmt) -> Stmt {
    // `for i, (key, value) in ...` is `for i, t in ...` with `key, value = t` first in
    // the body.
    let (target, nested) = match self.target(&for_stmt.target) {
      Some(target @ (AssignTarget::Name(_) | AssignTarget::Tuple { .. })) => (target, Vec::new()),
      _ => match self.unpacking(&for_stmt.target, true) {
        Some(unpacking) => unpacking,
        None => return unsupported(stmt),
      },
    };
    let mut iter = self.expr(&for_stmt.iter);
    if for_stmt.is_async {
      let span = self.span(iter);
      iter = self.alloc(
        Expr::Opaque {
          parts: vec![iter],
          gives_str: false,
        },
        span,
      );
    }
    let mut body = self.unpack_statements(nested);
    body.extend(self.block(&for_stmt.body));
    let orelse = self.block(&for_stmt.orelse);
    Stmt::For {
      target,
      iter,
      body,
      orelse,
    }
  }

  /// What `del target` removes, in order: a tuple or list of targets is each of them.
  fn delete_targets(&mut self, target: &ast::Expr, into: &mut Vec<DeleteTarget>) {
    match target {
      ast::Expr::Tuple(ast::ExprTuple { elts, .. }) | ast::Expr::List(ast::ExprList { elts, .. }) => {
        for target in elts {
          self.delete_targets(target, into);
        }
      }
      ast::Expr::Name(_) => into.push(DeleteTarget::Name(self.expr(target))),
      ast::Expr::Attribute(attribute) => into.push(DeleteTarget::Attribute(
        self.expr(&attribute.value),
        attribute.attr.as_str().to_string(),
      )),
      ast::Expr::Subscript(item) => {
        let object = self.expr(&item.value);
        match &*item.slice {
          ast::Expr::Slice(slice) => into.push(DeleteTarget::Slice {
            object,
            start: slice.lower.as_deref().map(|bound| self.expr(bound)),
            stop: slice.upper.as_deref().map(|bound| self.expr(bound)),
            step: slice.step.as_deref().map(|bound| self.expr(bound)),
          }),
          index => {
            let index = self.expr(index);
            self.deleted_keys.push(index);
            into.push(DeleteTarget::Item(object, index));
          }
        }
      }
      _ => unreachable!("checked by `deletable`"),
    }
  }

  pub(crate) fn expr(&mut self, expr: &ast::Expr) -> ExprId {
    let lowered = match expr {
      ast::Expr::NumberLiteral(number) => match &number.value {
        ast::Number::Int(int) => int.as_i64().map_or(UNSUPPORTED, Expr::Int),
        ast::Number::Float(float) => Expr::Float(*float),
        ast::Number::Complex { .. } => UNSUPPORTED,
      },
      ast::Expr::StringLiteral(string) => Expr::Str(string.value.to_str().to_string()),
      ast::Expr::BytesLiteral(_) => Expr::Bytes,
      ast::Expr::BooleanLiteral(boolean) => Expr::Bool(boolean.value),
      ast::Expr::NoneLiteral(_) => Expr::None,
      ast::Expr::Name(name) => Expr::Name(self.name(name.id.as_str())),
      ast::Expr::Attribute(attribute) => Expr::Attribute {
        object: self.expr(&attribute.value),
        attr: self.mangle(attribute.attr.as_str()),
      },
      ast::Expr::Call(call) => self.call(call, expr),
      ast::Expr::BinOp(binary) => match expression_op(binary.op) {
        Some(op) => Expr::Binary {
          op,
          lhs: self.expr(&binary.left),
          rhs: self.expr(&binary.right),
        },
        None => Expr::Opaque {
          parts: vec![self.expr(&binary.left), self.expr(&binary.right)],
          gives_str: false,
        },
      },
      ast::Expr::UnaryOp(unary) => {
        let op = match unary.op {
          ast::UnaryOp::Not => Some(UnaryOp::Not),
          ast::UnaryOp::USub => Some(UnaryOp::Neg),
          ast::UnaryOp::UAdd => Some(UnaryOp::Pos),
          ast::UnaryOp::Invert => Some(UnaryOp::Invert),
        };
        match op {
          Some(op) => Expr::Unary {
            op,
            operand: self.expr(&unary.operand),
          },
          None => Expr::Opaque {
            parts: vec![self.expr(&unary.operand)],
            gives_str: false,
          },
        }
      }
      ast::Expr::Compare(compare) => {
        if compare.ops.len() > 1 {
          return self.comparison_chain(compare);
        }
        match (compare.ops.first(), &*compare.operands) {
          (Some(op), [lhs, rhs]) => {
            let lhs = self.expr(lhs);
            let rhs = self.expr(rhs);
            comparison(*op, lhs, rhs)
          }
          _ => Expr::Opaque {
            parts: compare
              .operands
              .iter()
              .map(|operand| self.expr(operand))
              .collect(),
            gives_str: false,
          },
        }
      }
      ast::Expr::BoolOp(bool_op) => {
        let op = match bool_op.op {
          ast::BoolOp::And => BoolOp::And,
          ast::BoolOp::Or => BoolOp::Or,
        };
        // `a and b and c` becomes `a and (b and c)`, which evaluates identically.
        let mut operands = self.exprs(&bool_op.values);
        let mut rhs = operands.pop().expect("a boolean operation has operands");
        while let Some(lhs) = operands.pop() {
          let span = TextRange::new(self.span(lhs).start(), self.span(rhs).end());
          rhs = self.alloc(Expr::BoolOp { op, lhs, rhs }, span);
        }
        return rhs;
      }
      ast::Expr::If(if_exp) => Expr::IfExp {
        test: self.expr(&if_exp.test),
        body: self.expr(&if_exp.body),
        orelse: self.expr(&if_exp.orelse),
      },
      ast::Expr::List(list) if !has_unpacking(&list.elts) => Expr::List(self.exprs(&list.elts)),
      ast::Expr::Tuple(tuple) if !has_unpacking(&tuple.elts) => {
        Expr::Tuple(self.exprs(&tuple.elts))
      }
      ast::Expr::Set(set) if !has_unpacking(&set.elts) => Expr::Set(self.exprs(&set.elts)),
      ast::Expr::List(ast::ExprList { elts, .. })
      | ast::Expr::Tuple(ast::ExprTuple { elts, .. })
      | ast::Expr::Set(ast::ExprSet { elts, .. })
        if !matches!(expr, ast::Expr::List(ast::ExprList { ctx: ast::ExprContext::Store, .. })
          | ast::Expr::Tuple(ast::ExprTuple { ctx: ast::ExprContext::Store, .. })) =>
      {
        let kind = match expr {
          ast::Expr::List(_) => DisplayKind::List,
          ast::Expr::Tuple(_) => DisplayKind::Tuple,
          _ => DisplayKind::Set,
        };
        Expr::UnpackingDisplay {
          kind,
          items: elts
            .iter()
            .map(|item| match item {
              ast::Expr::Starred(starred) => (self.expr(&starred.value), true),
              item => (self.expr(item), false),
            })
            .collect(),
        }
      }
      // A `None` key is `**other`.
      ast::Expr::Dict(dict) if dict.items.iter().all(|item| item.key.is_some()) => Expr::Dict(
        dict
          .items
          .iter()
          .map(|item| {
            let key = self.expr(item.key.as_ref().expect("checked above"));
            (key, self.expr(&item.value))
          })
          .collect(),
      ),
      ast::Expr::Dict(dict) => Expr::UnpackingDict(
        dict
          .items
          .iter()
          .map(|item| {
            let key = item.key.as_ref().map(|key| self.expr(key));
            (key, self.expr(&item.value))
          })
          .collect(),
      ),
      ast::Expr::Subscript(subscript) if !subscript.slice.is_slice_expr() => Expr::Subscript {
        object: self.expr(&subscript.value),
        index: self.expr(&subscript.slice),
      },
      // `items[start:stop:step]`.
      ast::Expr::Subscript(subscript) if subscript.ctx == ast::ExprContext::Load => {
        let object = self.expr(&subscript.value);
        match &*subscript.slice {
          ast::Expr::Slice(slice) => Expr::Slice {
            object,
            start: slice.lower.as_deref().map(|bound| self.expr(bound)),
            stop: slice.upper.as_deref().map(|bound| self.expr(bound)),
            step: slice.step.as_deref().map(|bound| self.expr(bound)),
          },
          other => Expr::Opaque {
            parts: vec![object, self.expr(other)],
            gives_str: false,
          },
        }
      }
      ast::Expr::Slice(slice) => Expr::SliceObject {
        start: slice.lower.as_deref().map(|bound| self.expr(bound)),
        stop: slice.upper.as_deref().map(|bound| self.expr(bound)),
        step: slice.step.as_deref().map(|bound| self.expr(bound)),
      },
      ast::Expr::FString(fstring) => self.fstring(fstring),
      ast::Expr::Yield(suspend) => {
        let value = suspend.value.as_deref().map(|value| self.expr(value));
        Expr::Suspend(SuspendKind::Yield, value)
      }
      ast::Expr::YieldFrom(suspend) => {
        let value = self.expr(&suspend.value);
        Expr::Suspend(SuspendKind::YieldFrom, Some(value))
      }
      ast::Expr::Await(suspend) => {
        let value = self.expr(&suspend.value);
        Expr::Suspend(SuspendKind::Await, Some(value))
      }
      ast::Expr::Lambda(lambda) => self.lambda(lambda),
      ast::Expr::ListComp(comp) => self
        .comprehension(ComprehensionKind::List, &comp.elt, None, &comp.generators)
        .unwrap_or(UNSUPPORTED),
      ast::Expr::SetComp(comp) => self
        .comprehension(ComprehensionKind::Set, &comp.elt, None, &comp.generators)
        .unwrap_or(UNSUPPORTED),
      ast::Expr::Generator(comp) => {
        let mut lowered = self
          .comprehension(
            ComprehensionKind::Generator,
            &comp.elt,
            None,
            &comp.generators,
          )
          .unwrap_or(UNSUPPORTED);
        if let Expr::Comprehension(comprehension) = &mut lowered {
          comprehension.held_until = self.held_generators.get(&expr.range()).copied();
        }
        lowered
      }
      ast::Expr::DictComp(comp) => match &comp.key {
        Some(key) => self
          .comprehension(
            ComprehensionKind::Dict,
            key,
            Some(&comp.value),
            &comp.generators,
          )
          .unwrap_or(UNSUPPORTED),
        None => UNSUPPORTED,
      },
      ast::Expr::Named(named) => match &*named.target {
        ast::Expr::Name(target) => Expr::Named {
          target: target.id.as_str().to_string(),
          value: self.expr(&named.value),
        },
        _ => UNSUPPORTED,
      },
      _ => UNSUPPORTED,
    };
    // Its sub-expressions were not lowered, but a `:=` among them still binds.
    let lowered = match lowered {
      Expr::Unsupported { .. } => {
        let exposed = names_exposed_by_expr(expr);
        Expr::Unsupported {
          binds: walrus_targets(expr),
          reads: exposed.reads,
          calls: exposed.calls,
          operands: exposed.operands,
        }
      }
      lowered => lowered,
    };
    self.alloc(lowered, expr.range())
  }

  /// `a < b < c`: `b < c` is compared only if `a < b` holds, with `b` evaluated once. As `a < (t :=
  /// b) and t < c`, `t` a temporary.
  fn comparison_chain(&mut self, compare: &ast::ExprCompare) -> ExprId {
    let last = compare.ops.len() - 1;
    let mut left = self.expr(&compare.operands[0]);
    let mut comparisons = Vec::new();
    for (index, (op, right)) in compare.ops.iter().zip(&compare.operands[1..]).enumerate() {
      let mut right_id = self.expr(right);
      let mut next = None;
      if index < last {
        let temporary = self.temporary();
        let span = self.span(right_id);
        right_id = self.alloc(
          Expr::Named {
            target: temporary.clone(),
            value: right_id,
          },
          span,
        );
        next = Some(self.alloc(Expr::Name(temporary), span));
      }
      let span = TextRange::new(self.span(left).start(), self.span(right_id).end());
      let comparison = comparison(*op, left, right_id);
      comparisons.push(self.alloc(comparison, span));
      if let Some(next) = next {
        left = next;
      }
    }
    let mut rhs = comparisons.pop().expect("a chain has comparisons");
    while let Some(lhs) = comparisons.pop() {
      let span = TextRange::new(self.span(lhs).start(), self.span(rhs).end());
      rhs = self.alloc(
        Expr::BoolOp {
          op: BoolOp::And,
          lhs,
          rhs,
        },
        span,
      );
    }
    rhs
  }

  /// An f-string (2.4.3), each piece as it is written.
  fn fstring(&mut self, fstring: &ast::ExprFString) -> Expr {
    let mut pieces = Vec::new();
    for part in fstring.value.iter() {
      match part {
        ast::FStringPartRef::Literal(literal) => {
          pieces.push(FStringPiece::Text(literal.value.to_string()));
        }
        ast::FStringPartRef::FString(string) => {
          for element in string.elements.iter() {
            match element {
              ast::InterpolatedStringElement::Literal(literal) => {
                pieces.push(FStringPiece::Text(literal.value.to_string()));
              }
              ast::InterpolatedStringElement::Interpolation(element)
                if matches!(element.conversion, ast::ConversionFlag::None | ast::ConversionFlag::Str)
                  && element.format_spec.is_none()
                  && element.debug_text.is_none() =>
              {
                pieces.push(FStringPiece::Value(self.expr(&element.expression)));
              }
              // A conversion to `repr` or `str`, and a spec written out without fields.
              ast::InterpolatedStringElement::Interpolation(element)
                if element.debug_text.is_none()
                  && matches!(
                    element.conversion,
                    ast::ConversionFlag::None | ast::ConversionFlag::Str | ast::ConversionFlag::Repr
                  )
                  && element.format_spec.as_ref().is_none_or(|spec| {
                    spec.elements.interpolations().next().is_none()
                  }) =>
              {
                let conversion = match element.conversion {
                  ast::ConversionFlag::Repr => Some('r'),
                  ast::ConversionFlag::Str => Some('s'),
                  _ => None,
                };
                let spec = element.format_spec.as_ref().map_or(String::new(), |spec| {
                  spec
                    .elements
                    .iter()
                    .filter_map(|part| match part {
                      ast::InterpolatedStringElement::Literal(literal) => Some(literal.value.to_string()),
                      ast::InterpolatedStringElement::Interpolation(_) => None,
                    })
                    .collect()
                });
                pieces.push(FStringPiece::Spec {
                  value: self.expr(&element.expression),
                  conversion,
                  spec,
                });
              }
              ast::InterpolatedStringElement::Interpolation(element) => {
                let mut parts = Vec::new();
                self.interpolation(element, &mut parts);
                pieces.push(FStringPiece::Formatted(parts));
              }
            }
          }
        }
      }
    }
    Expr::FString(pieces)
  }

  /// A `lambda`: a function whose body returns its expression (6.14).
  fn lambda(&mut self, lambda: &ast::ExprLambda) -> Expr {
    let free_names = outer_names_of_lambda(lambda);
    let enclosed = self.enclosed(&free_names);
    let locals: Vec<String> = {
      let parameters = lambda.parameters.iter().flat_map(|parameters| parameters.iter());
      let mut names: Vec<String> = parameters.map(|param| param.name().as_str().to_string()).collect();
      names.sort_unstable();
      names
    };
    let params = match &lambda.parameters {
      Some(parameters) => self.params(parameters),
      None => Vec::new(),
    };
    let vararg = lambda.parameters.as_ref().and_then(|p| p.vararg.as_ref());
    let kwarg = lambda.parameters.as_ref().and_then(|p| p.kwarg.as_ref());
    let forwards = match &lambda.parameters {
      Some(parameters) => forwarded(parameters, |visitor| {
        ast::visitor::Visitor::visit_expr(visitor, &lambda.body);
      }),
      None => (None, None),
    };
    self.forwardable.push(forwards);
    self.enclosing_locals.push(locals.clone());
    let value = self.in_function(|this| this.expr(&lambda.body));
    self.enclosing_locals.pop();
    self.forwardable.pop();
    Expr::Lambda(Box::new(FunctionDef {
      name: LAMBDA.to_string(),
      name_span: lambda.range(),
      params,
      has_varargs: vararg.is_some(),
      has_kwargs: kwarg.is_some(),
      vararg: vararg.map(|p| p.name.as_str().to_string()),
      kwarg: kwarg.map(|p| p.name.as_str().to_string()),
      is_decorated: false,
      decorators: Vec::new(),
      is_deferred: false,
      is_generator: false,
      is_coroutine: false,
      free_names,
      enclosed,
      rebinds: Vec::new(),
      writes_through_sys_modules: crate::binds::expr_writes_through_sys_modules(&lambda.body),
      locals,
      annotation_callees: Vec::new(),
      returns: None,
      // What it reads and sets is not a method's: it is not known to be given an object.
      on_first: Default::default(),
      fills_a_param: crate::binds::lambda_fills_a_param(lambda),
      // A lambda's `setattr` is counted with the statement it is in.
      assigned_not_on_self: Vec::new(),
      has_return: true,
      is_declaration: false,
      is_overloaded: false,
      body: vec![Stmt::Return { value: Some(value) }],
    }))
  }
}
