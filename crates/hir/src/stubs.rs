//! What a type stub (`.pyi`) says a module defines.
//!
//! Only the names are read for now, not their types: enough to tell that a module has no
//! attribute by some name. A stub describes every Python version and platform at once, with
//! branches on `sys.version_info` and `sys.platform`; a name bound in any branch counts.

use std::collections::HashSet;

use ruff_python_ast::{self as ast, PySourceType};
use ruff_python_parser::parse_unchecked_source;

/// The module-level names of a stub.
#[derive(Debug, Default)]
pub struct StubFacts {
  /// Every name bound at module level, in any branch, imports included.
  pub names: HashSet<String>,
  /// `from <dots><module> import *`, which brings in more.
  pub star_imports: Vec<(u32, Option<String>)>,
  /// The stub defines a module-level `__getattr__`: it does not list everything.
  pub incomplete: bool,
}

/// Reads the stub `source`.
pub fn stub_facts(source: &str) -> StubFacts {
  let parsed = parse_unchecked_source(source, PySourceType::Stub);
  let mut facts = StubFacts::default();
  collect(&parsed.syntax().body, &mut facts);
  facts
}

fn collect(body: &[ast::Stmt], facts: &mut StubFacts) {
  for stmt in body {
    match stmt {
      ast::Stmt::FunctionDef(def) => {
        if def.name.as_str() == "__getattr__" {
          facts.incomplete = true;
        }
        facts.names.insert(def.name.as_str().to_string());
      }
      ast::Stmt::ClassDef(def) => {
        facts.names.insert(def.name.as_str().to_string());
      }
      ast::Stmt::Assign(assign) => {
        for target in &assign.targets {
          bind_target(target, facts);
        }
      }
      ast::Stmt::AnnAssign(assign) => bind_target(&assign.target, facts),
      ast::Stmt::AugAssign(assign) => bind_target(&assign.target, facts),
      ast::Stmt::TypeAlias(alias) => bind_target(&alias.name, facts),
      ast::Stmt::Import(import) => {
        for alias in &import.names {
          let bound = match &alias.asname {
            Some(asname) => asname.as_str(),
            None => alias.name.as_str().split('.').next().unwrap_or_default(),
          };
          facts.names.insert(bound.to_string());
        }
      }
      ast::Stmt::ImportFrom(import) => {
        for alias in &import.names {
          if alias.name.as_str() == "*" {
            let module = import
              .module
              .as_ref()
              .map(|module| module.as_str().to_string());
            facts.star_imports.push((import.level, module));
          } else {
            let bound = alias.asname.as_ref().unwrap_or(&alias.name);
            facts.names.insert(bound.as_str().to_string());
          }
        }
      }
      ast::Stmt::If(branch) => {
        collect(&branch.body, facts);
        for clause in &branch.elif_else_clauses {
          collect(&clause.body, facts);
        }
      }
      ast::Stmt::Try(try_stmt) => {
        collect(&try_stmt.body, facts);
        for handler in &try_stmt.handlers {
          let ast::ExceptHandler::ExceptHandler(handler) = handler;
          collect(&handler.body, facts);
        }
        collect(&try_stmt.orelse, facts);
        collect(&try_stmt.finalbody, facts);
      }
      _ => {}
    }
  }
}

fn bind_target(target: &ast::Expr, facts: &mut StubFacts) {
  match target {
    ast::Expr::Name(name) => {
      facts.names.insert(name.id.as_str().to_string());
    }
    ast::Expr::Tuple(tuple) => tuple.elts.iter().for_each(|item| bind_target(item, facts)),
    ast::Expr::List(list) => list.elts.iter().for_each(|item| bind_target(item, facts)),
    _ => {}
  }
}
