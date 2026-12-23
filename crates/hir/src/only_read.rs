//! Module-level collections the file only ever reads.
//!
//! A dict, list or set changes only through an operation applied to it: an item stored or
//! deleted, a method that changes it, or code it is handed to (Built-in Types, "Mapping Types",
//! "Mutable Sequence Types", "Set Types"). A function body reads a module-level name when it runs
//! (4.2.2), so what such an object holds then is what the code between its making and that
//! moment did to it. When the name is bound once, to a display, and every place in the file that
//! names it only reads from it (an item, `.get()`, `in`, going through it, a builtin that copies
//! or measures it), nothing in the file can have changed it: it holds what it was made with.
//! Whether other files may reach it is for the checker to say, from [`mentioned_names`].

use ruff_python_ast::visitor::{self, Visitor};
use ruff_python_ast::{self as ast, ExprContext};
use std::collections::HashSet;

/// Methods of dict, list and set that do not change the object.
const READING_METHODS: &[&str] = &[
  "get", "keys", "values", "items", "copy", "count", "index", "__contains__", "__getitem__",
  "__len__", "__iter__", "issubset", "issuperset", "isdisjoint", "union", "intersection",
  "difference", "symmetric_difference",
];

/// Builtins that only read what they are given (or copy it): they keep no hold of it that can
/// change it later.
const READING_BUILTINS: &[&str] = &[
  "len", "sorted", "list", "tuple", "set", "frozenset", "dict", "any", "all", "min", "max", "sum",
  "enumerate", "zip", "iter", "reversed", "repr", "str", "bool", "isinstance", "print", "map",
  "filter", "reveal_type",
];

/// The names bound once at module level, by a plain assignment of a dict, list or set display,
/// that every other place in the file only reads from. `module_names` are the names bound at
/// module level (a builtin one of them stands for is not the builtin).
pub(crate) fn only_read_names(body: &[ast::Stmt], module_names: &[String]) -> Vec<String> {
  let mut candidates: Vec<String> = Vec::new();
  for stmt in body {
    let (target, value) = match stmt {
      ast::Stmt::Assign(assign) if assign.targets.len() == 1 => (&assign.targets[0], &*assign.value),
      ast::Stmt::AnnAssign(ast::StmtAnnAssign {
        target,
        value: Some(value),
        ..
      }) => (&**target, &**value),
      _ => continue,
    };
    if let ast::Expr::Name(name) = target
      && matches!(value, ast::Expr::Dict(_) | ast::Expr::List(_) | ast::Expr::Set(_))
    {
      candidates.push(name.id.as_str().to_string());
    }
  }
  if candidates.is_empty() {
    return candidates;
  }
  let mut uses = Uses {
    escaped: HashSet::new(),
    module_names,
  };
  for stmt in body {
    match stmt {
      // The binding itself: its value is read like anything else.
      ast::Stmt::Assign(assign)
        if assign.targets.len() == 1 && matches!(&assign.targets[0], ast::Expr::Name(_)) =>
      {
        uses.visit_expr(&assign.value);
      }
      ast::Stmt::AnnAssign(ast::StmtAnnAssign {
        target,
        value: Some(value),
        annotation,
        ..
      }) if matches!(&**target, ast::Expr::Name(_)) => {
        uses.visit_expr(value);
        uses.visit_expr(annotation);
      }
      stmt => uses.visit_stmt(stmt),
    }
  }
  // Bound by two statements: one of them is not the display.
  let mut seen = HashSet::new();
  let mut twice = HashSet::new();
  for stmt in body {
    for name in crate::binds::bound_names(stmt).0 {
      if !seen.insert(name.clone()) {
        twice.insert(name);
      }
    }
  }
  candidates.retain(|name| !uses.escaped.contains(name) && !twice.contains(name));
  candidates.sort();
  candidates.dedup();
  candidates
}

/// Every attribute name the file writes anywhere (`x.name`, read or set), and every name it
/// imports from a module by name: how another file can reach a module-level name of this one.
pub(crate) fn mentioned_names(body: &[ast::Stmt]) -> Vec<String> {
  let mut found = Mentions(Vec::new());
  for stmt in body {
    found.visit_stmt(stmt);
  }
  let mut names = found.0;
  names.sort();
  names.dedup();
  names
}

struct Mentions(Vec<String>);

impl<'a> Visitor<'a> for Mentions {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    if let ast::Stmt::ImportFrom(import) = stmt {
      self.0.extend(import.names.iter().map(|alias| alias.name.as_str().to_string()));
    }
    visitor::walk_stmt(self, stmt);
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    if let ast::Expr::Attribute(attribute) = expr {
      self.0.push(attribute.attr.as_str().to_string());
    }
    // `getattr(module, "name")` and the like name it in a string.
    if let ast::Expr::StringLiteral(literal) = expr {
      let text = literal.value.to_str();
      if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        self.0.push(text.to_string());
      }
    }
    visitor::walk_expr(self, expr);
  }
}

/// The names some place in the file uses other than by reading from what they hold.
struct Uses<'n> {
  escaped: HashSet<String>,
  module_names: &'n [String],
}

impl Uses<'_> {
  /// `expr` is read from where it stands: a name there is not handed on.
  fn read(&mut self, expr: &ast::Expr) {
    match expr {
      ast::Expr::Name(name) if name.ctx == ExprContext::Load => {}
      ast::Expr::Starred(starred) => self.read(&starred.value),
      expr => self.visit_expr(expr),
    }
  }

  fn reading_builtin(&self, func: &ast::Expr) -> bool {
    matches!(func, ast::Expr::Name(name)
      if READING_BUILTINS.contains(&name.id.as_str()) && !self.module_names.iter().any(|bound| bound == name.id.as_str()))
  }
}

impl<'a> Visitor<'a> for Uses<'_> {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      ast::Stmt::For(for_stmt) => {
        self.read(&for_stmt.iter);
        self.visit_expr(&for_stmt.target);
        self.visit_body(&for_stmt.body);
        self.visit_body(&for_stmt.orelse);
      }
      ast::Stmt::Global(global) => {
        self.escaped.extend(global.names.iter().map(|name| name.as_str().to_string()));
      }
      ast::Stmt::Nonlocal(nonlocal) => {
        self.escaped.extend(nonlocal.names.iter().map(|name| name.as_str().to_string()));
      }
      _ => visitor::walk_stmt(self, stmt),
    }
  }

  fn visit_comprehension(&mut self, comprehension: &'a ast::Comprehension) {
    self.read(&comprehension.iter);
    self.visit_expr(&comprehension.target);
    for condition in &comprehension.ifs {
      self.visit_expr(condition);
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      // Anywhere else: handed on, bound, or deleted.
      ast::Expr::Name(name) => {
        self.escaped.insert(name.id.as_str().to_string());
      }
      ast::Expr::Subscript(subscript) if subscript.ctx == ExprContext::Load => {
        self.read(&subscript.value);
        self.visit_expr(&subscript.slice);
      }
      ast::Expr::Call(call) => {
        match &*call.func {
          ast::Expr::Attribute(method) if READING_METHODS.contains(&method.attr.as_str()) => {
            self.read(&method.value);
          }
          func if self.reading_builtin(func) => {
            for argument in call.arguments.args.iter() {
              self.read(argument);
            }
            for keyword in call.arguments.keywords.iter() {
              self.visit_expr(&keyword.value);
            }
            return;
          }
          func => self.visit_expr(func),
        }
        // `f(*items)` and `f(**mapping)` hand on copies.
        for argument in call.arguments.args.iter() {
          match argument {
            ast::Expr::Starred(starred) => self.read(&starred.value),
            argument => self.visit_expr(argument),
          }
        }
        for keyword in call.arguments.keywords.iter() {
          match keyword.arg {
            None => self.read(&keyword.value),
            Some(_) => self.visit_expr(&keyword.value),
          }
        }
      }
      ast::Expr::Compare(compare) => {
        for operand in compare.operands.iter() {
          self.read(operand);
        }
      }
      // `{**mapping}`, `[*items]`: copies.
      ast::Expr::Dict(dict) => {
        for item in &dict.items {
          match &item.key {
            None => self.read(&item.value),
            Some(key) => {
              self.visit_expr(key);
              self.visit_expr(&item.value);
            }
          }
        }
      }
      ast::Expr::List(ast::ExprList { elts, .. })
      | ast::Expr::Tuple(ast::ExprTuple { elts, .. })
      | ast::Expr::Set(ast::ExprSet { elts, .. }) => {
        for element in elts {
          match element {
            ast::Expr::Starred(starred) => self.read(&starred.value),
            element => self.visit_expr(element),
          }
        }
      }
      _ => visitor::walk_expr(self, expr),
    }
  }
}

/// Module-level names bound by a statement that may run more than once, or deleted: bound
/// inside a module-level `for` or `while` (its target too), or named by `del` anywhere in the
/// file. What such a name holds is not fixed by its one binding statement.
pub(crate) fn unsteady_names(body: &[ast::Stmt]) -> Vec<String> {
  fn in_loops(stmt: &ast::Stmt, looping: bool, found: &mut Vec<String>) {
    fn body_of(stmt: &ast::Stmt) -> Vec<&ast::Stmt> {
      match stmt {
        ast::Stmt::If(branch) => branch
          .body
          .iter()
          .chain(branch.elif_else_clauses.iter().flat_map(|clause| clause.body.iter()))
          .collect(),
        ast::Stmt::Try(block) => block
          .body
          .iter()
          .chain(block.handlers.iter().flat_map(|handler| match handler {
            ast::ExceptHandler::ExceptHandler(handler) => handler.body.iter(),
          }))
          .chain(block.orelse.iter())
          .chain(block.finalbody.iter())
          .collect(),
        ast::Stmt::With(with) => with.body.iter().collect(),
        ast::Stmt::Match(matched) => matched.cases.iter().flat_map(|case| case.body.iter()).collect(),
        ast::Stmt::For(for_stmt) => for_stmt.body.iter().chain(for_stmt.orelse.iter()).collect(),
        ast::Stmt::While(while_stmt) => while_stmt.body.iter().chain(while_stmt.orelse.iter()).collect(),
        _ => Vec::new(),
      }
    }
    let looping = looping || matches!(stmt, ast::Stmt::For(_) | ast::Stmt::While(_));
    if looping {
      found.extend(crate::binds::bound_names(stmt).0);
    }
    for inner in body_of(stmt) {
      in_loops(inner, looping, found);
    }
  }
  let mut found = Vec::new();
  for stmt in body {
    in_loops(stmt, false, &mut found);
  }
  let mut deleted = Deleted(Vec::new());
  for stmt in body {
    deleted.visit_stmt(stmt);
  }
  found.extend(deleted.0);
  found.sort();
  found.dedup();
  found
}

struct Deleted(Vec<String>);

impl<'a> Visitor<'a> for Deleted {
  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    if let ast::Expr::Name(name) = expr
      && name.ctx == ExprContext::Del
    {
      self.0.push(name.id.as_str().to_string());
    }
    visitor::walk_expr(self, expr);
  }
}

/// The names the file's string literals may name an attribute by: one that is an identifier, or
/// the last part of a dotted one (`mock.patch("pkg.mod.NAME")`), sorted.
pub(crate) fn names_in_strings(body: &[ast::Stmt]) -> Vec<String> {
  struct Strings(Vec<String>);
  impl<'a> Visitor<'a> for Strings {
    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      if let ast::Expr::StringLiteral(literal) = expr {
        let text = literal.value.to_str();
        let last = text.rsplit('.').next().unwrap_or("");
        let dotted = text.split('.').all(|part| {
          !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        if dotted && !last.is_empty() {
          self.0.push(last.to_string());
        }
      }
      visitor::walk_expr(self, expr);
    }
  }
  let mut found = Strings(Vec::new());
  for stmt in body {
    found.visit_stmt(stmt);
  }
  let mut names = found.0;
  names.sort();
  names.dedup();
  names
}
