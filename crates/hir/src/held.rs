//! Generator expressions a function holds in a name and goes through once, where it holds them.
//!
//! A generator expression runs as it is gone through (6.2.8): its first iterable is evaluated
//! where it is written, and the rest each time an item is asked for, reading what names and
//! objects hold then. When a function binds one to a local name, reads the name once, later in
//! the same block and not in a loop that block does not repeat, and nothing else can reach the
//! name (no closure, `global`, `del`, `locals()`), that one read is the only place it can be gone
//! through: it runs there, if at all.

use std::collections::HashMap;

use diagnostics::{Ranged, TextRange};
use ruff_python_ast::visitor::{self, Visitor};
use ruff_python_ast::{self as ast, ExprContext};

/// For each generator expression of `body` (a function's) held in a name as above: where it is
/// written, and where the name is read.
pub(crate) fn held_generators(body: &[ast::Stmt]) -> HashMap<TextRange, TextRange> {
  let mut uses = Uses::default();
  uses.visit_body(body);
  let mut found = HashMap::new();
  if !uses.introspects {
    in_blocks(body, &uses, &mut found);
  }
  found
}

/// How each name is used anywhere in a function's body, nested scopes included.
#[derive(Default)]
struct Uses {
  /// Reads, by name.
  loads: HashMap<String, usize>,
  /// Bindings and deletions, by name, and names declared `global` or `nonlocal`.
  stores: HashMap<String, usize>,
  /// Something that reads or writes names by their names (`locals()`, `exec`).
  introspects: bool,
}

impl Uses {
  fn store(&mut self, name: &str) {
    *self.stores.entry(name.to_string()).or_default() += 1;
  }

  fn store_identifier(&mut self, name: Option<&ast::Identifier>) {
    if let Some(name) = name {
      self.store(name.as_str());
    }
  }
}

impl<'a> Visitor<'a> for Uses {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      ast::Stmt::FunctionDef(def) => self.store(def.name.as_str()),
      ast::Stmt::ClassDef(def) => self.store(def.name.as_str()),
      ast::Stmt::Import(import) => {
        for alias in &import.names {
          let bound = alias.asname.as_ref().map_or_else(
            || alias.name.as_str().split('.').next().unwrap_or_default(),
            ast::Identifier::as_str,
          );
          self.store(bound);
        }
      }
      ast::Stmt::ImportFrom(import) => {
        for alias in &import.names {
          self.store(alias.asname.as_ref().unwrap_or(&alias.name).as_str());
        }
      }
      ast::Stmt::Global(ast::StmtGlobal { names, .. })
      | ast::Stmt::Nonlocal(ast::StmtNonlocal { names, .. }) => {
        for name in names {
          self.store(name.as_str());
        }
      }
      _ => {}
    }
    visitor::walk_stmt(self, stmt);
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    if let ast::Expr::Name(name) = expr {
      let id = name.id.as_str();
      if matches!(id, "locals" | "vars" | "exec" | "eval" | "execfile") {
        self.introspects = true;
      }
      match name.ctx {
        ExprContext::Load => *self.loads.entry(id.to_string()).or_default() += 1,
        _ => self.store(id),
      }
    }
    visitor::walk_expr(self, expr);
  }

  fn visit_except_handler(&mut self, handler: &'a ast::ExceptHandler) {
    let ast::ExceptHandler::ExceptHandler(inner) = handler;
    self.store_identifier(inner.name.as_ref());
    visitor::walk_except_handler(self, handler);
  }

  fn visit_pattern(&mut self, pattern: &'a ast::Pattern) {
    match pattern {
      ast::Pattern::MatchAs(pattern) => self.store_identifier(pattern.name.as_ref()),
      ast::Pattern::MatchStar(pattern) => self.store_identifier(pattern.name.as_ref()),
      ast::Pattern::MatchMapping(pattern) => self.store_identifier(pattern.rest.as_ref()),
      _ => {}
    }
    visitor::walk_pattern(self, pattern);
  }
}

/// Looks through `block`, and the blocks inside its statements (not those of definitions in
/// it), for a generator expression bound to a name that is bound once and read once.
fn in_blocks(block: &[ast::Stmt], uses: &Uses, found: &mut HashMap<TextRange, TextRange>) {
  for (index, stmt) in block.iter().enumerate() {
    let held = match stmt {
      ast::Stmt::Assign(assign) => match assign.targets.as_slice() {
        [ast::Expr::Name(name)] => Some((name, &*assign.value)),
        _ => None,
      },
      ast::Stmt::AnnAssign(ast::StmtAnnAssign {
        target,
        value: Some(value),
        ..
      }) => match &**target {
        ast::Expr::Name(name) => Some((name, &**value)),
        _ => None,
      },
      _ => None,
    };
    if let Some((name, generator @ ast::Expr::Generator(_))) = held {
      let id = name.id.as_str();
      if uses.stores.get(id) == Some(&1)
        && uses.loads.get(id) == Some(&1)
        && let Some(read) = read_once_in(&block[index + 1..], id)
      {
        found.insert(generator.range(), read);
      }
    }
    match stmt {
      ast::Stmt::If(stmt) => {
        in_blocks(&stmt.body, uses, found);
        for clause in &stmt.elif_else_clauses {
          in_blocks(&clause.body, uses, found);
        }
      }
      ast::Stmt::For(ast::StmtFor { body, orelse, .. })
      | ast::Stmt::While(ast::StmtWhile { body, orelse, .. }) => {
        in_blocks(body, uses, found);
        in_blocks(orelse, uses, found);
      }
      ast::Stmt::With(stmt) => in_blocks(&stmt.body, uses, found),
      ast::Stmt::Try(stmt) => {
        in_blocks(&stmt.body, uses, found);
        for handler in &stmt.handlers {
          let ast::ExceptHandler::ExceptHandler(handler) = handler;
          in_blocks(&handler.body, uses, found);
        }
        in_blocks(&stmt.orelse, uses, found);
        in_blocks(&stmt.finalbody, uses, found);
      }
      ast::Stmt::Match(stmt) => {
        for case in &stmt.cases {
          in_blocks(&case.body, uses, found);
        }
      }
      _ => {}
    }
  }
}

/// Where `stmts` read `name`, if they do, at a place each run of them reaches at most once: not
/// in a loop's body or condition (a `for`'s iterable is evaluated once), nor in a definition,
/// lambda or comprehension (the first iterable of a comprehension is evaluated around it).
fn read_once_in(stmts: &[ast::Stmt], name: &str) -> Option<TextRange> {
  let mut finder = Finder {
    name,
    repeated: 0,
    found: None,
  };
  finder.visit_body(stmts);
  finder.found.filter(|(_, repeated)| !repeated).map(|(at, _)| at)
}

struct Finder<'n> {
  name: &'n str,
  /// How many places that may run more than once, or later, are around what is visited.
  repeated: usize,
  /// Where the name is read, and whether that may run more than once.
  found: Option<(TextRange, bool)>,
}

impl Finder<'_> {
  fn repeated<T>(&mut self, visit: impl FnOnce(&mut Self) -> T) -> T {
    self.repeated += 1;
    let visited = visit(self);
    self.repeated -= 1;
    visited
  }
}

impl<'a> Visitor<'a> for Finder<'_> {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      ast::Stmt::For(stmt) => {
        self.visit_expr(&stmt.iter);
        self.repeated(|this| {
          this.visit_expr(&stmt.target);
          this.visit_body(&stmt.body);
        });
        self.visit_body(&stmt.orelse);
      }
      ast::Stmt::While(stmt) => {
        self.repeated(|this| {
          this.visit_expr(&stmt.test);
          this.visit_body(&stmt.body);
        });
        self.visit_body(&stmt.orelse);
      }
      ast::Stmt::FunctionDef(_) | ast::Stmt::ClassDef(_) => {
        self.repeated(|this| visitor::walk_stmt(this, stmt));
      }
      _ => visitor::walk_stmt(self, stmt),
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Name(name) if name.id.as_str() == self.name => {
        self.found = Some((name.range(), self.repeated > 0));
      }
      ast::Expr::Lambda(_) => self.repeated(|this| visitor::walk_expr(this, expr)),
      ast::Expr::ListComp(_)
      | ast::Expr::SetComp(_)
      | ast::Expr::DictComp(_)
      | ast::Expr::Generator(_) => {
        let (generators, parts): (&[ast::Comprehension], Vec<&ast::Expr>) = match expr {
          ast::Expr::ListComp(comp) => (&comp.generators, vec![&*comp.elt]),
          ast::Expr::SetComp(comp) => (&comp.generators, vec![&*comp.elt]),
          ast::Expr::DictComp(comp) => (
            &comp.generators,
            comp.key.as_deref().into_iter().chain([&*comp.value]).collect(),
          ),
          ast::Expr::Generator(comp) => (&comp.generators, vec![&*comp.elt]),
          _ => unreachable!("a comprehension is matched above"),
        };
        if let Some(first) = generators.first() {
          self.visit_expr(&first.iter);
        }
        // Everything else, the first iterable aside, runs once for each item, if at all.
        self.repeated(|this| {
          for part in parts {
            this.visit_expr(part);
          }
          for (index, generator) in generators.iter().enumerate() {
            this.visit_expr(&generator.target);
            if index > 0 {
              this.visit_expr(&generator.iter);
            }
            for condition in &generator.ifs {
              this.visit_expr(condition);
            }
          }
        });
      }
      _ => visitor::walk_expr(self, expr),
    }
  }
}
