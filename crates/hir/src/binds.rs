//! Facts about a piece of syntax that depend on Python's scoping: what an unmodelled statement
//! may rebind or mutate, and whether a function body makes it a generator.

use ruff_python_ast::visitor::{self, Visitor};
use ruff_python_ast::{self as ast, ExprContext};

/// Names `stmt` may bind (anywhere inside it, but not inside nested function or class bodies,
/// which have their own scope), plus names whose attributes or items it may assign.
pub(crate) fn bound_names(stmt: &ast::Stmt) -> Vec<String> {
  let mut collector = Collector { names: Vec::new() };
  collector.visit_stmt(stmt);
  collector.names
}

struct Collector {
  names: Vec<String>,
}

impl Collector {
  fn add(&mut self, name: &str) {
    if !self.names.iter().any(|existing| existing == name) {
      self.names.push(name.to_string());
    }
  }

  fn add_identifier(&mut self, identifier: &Option<ast::Identifier>) {
    if let Some(identifier) = identifier {
      self.add(identifier.as_str());
    }
  }
}

fn is_write(ctx: ExprContext) -> bool {
  matches!(ctx, ExprContext::Store | ExprContext::Del)
}

impl<'a> Visitor<'a> for Collector {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      // The definition binds its name; its body is a separate scope.
      ast::Stmt::FunctionDef(def) => self.add(def.name.as_str()),
      ast::Stmt::ClassDef(def) => self.add(def.name.as_str()),
      ast::Stmt::Import(import) => {
        for alias in &import.names {
          // `import a.b` binds `a`.
          let bound = alias.asname.as_ref().map_or_else(
            || alias.name.as_str().split('.').next().unwrap_or_default(),
            |asname| asname.as_str(),
          );
          self.add(bound);
        }
      }
      ast::Stmt::ImportFrom(import) => {
        for alias in &import.names {
          self.add(alias.asname.as_ref().unwrap_or(&alias.name).as_str());
        }
      }
      _ => visitor::walk_stmt(self, stmt),
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Name(name) if is_write(name.ctx) => self.add(name.id.as_str()),
      // `name.attr = ...` and `name[key] = ...` change what we know about `name`.
      ast::Expr::Attribute(ast::ExprAttribute { value, ctx, .. })
      | ast::Expr::Subscript(ast::ExprSubscript { value, ctx, .. })
        if is_write(*ctx) =>
      {
        if let ast::Expr::Name(name) = &**value {
          self.add(name.id.as_str());
        }
      }
      // `(name := value)`
      ast::Expr::Named(named) => {
        if let ast::Expr::Name(name) = &*named.target {
          self.add(name.id.as_str());
        }
      }
      _ => {}
    }
    visitor::walk_expr(self, expr);
  }

  fn visit_except_handler(&mut self, handler: &'a ast::ExceptHandler) {
    let ast::ExceptHandler::ExceptHandler(inner) = handler;
    self.add_identifier(&inner.name);
    visitor::walk_except_handler(self, handler);
  }

  fn visit_pattern(&mut self, pattern: &'a ast::Pattern) {
    match pattern {
      ast::Pattern::MatchAs(pattern) => self.add_identifier(&pattern.name),
      ast::Pattern::MatchStar(pattern) => self.add_identifier(&pattern.name),
      ast::Pattern::MatchMapping(pattern) => self.add_identifier(&pattern.rest),
      _ => {}
    }
    visitor::walk_pattern(self, pattern);
  }
}

/// Whether a function with this body is a generator: it has a `yield` of its own, not counting
/// those of functions, lambdas or classes nested in it.
pub(crate) fn contains_yield(body: &[ast::Stmt]) -> bool {
  let mut finder = YieldFinder { found: false };
  for stmt in body {
    finder.visit_stmt(stmt);
  }
  finder.found
}

struct YieldFinder {
  found: bool,
}

impl<'a> Visitor<'a> for YieldFinder {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    if !matches!(stmt, ast::Stmt::FunctionDef(_) | ast::Stmt::ClassDef(_)) {
      visitor::walk_stmt(self, stmt);
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Yield(_) | ast::Expr::YieldFrom(_) => self.found = true,
      ast::Expr::Lambda(_) => {}
      _ => visitor::walk_expr(self, expr),
    }
  }
}
