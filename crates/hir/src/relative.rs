//! Python 2's implicit relative imports: in a module of a package, `import helpers` and
//! `from helpers import shout` import the package's own `helpers` when it has one, before any
//! module of that name elsewhere (unless the module has `from __future__ import
//! absolute_import`). They are rewritten as the relative imports Python 3 needs for the same:
//! `from . import helpers`, `from .helpers import shout`.

use ruff_python_ast::{self as ast, AtomicNodeIndex, Stmt};

/// Rewrites the implicit relative imports of `body`, a module's, anywhere in it. `is_sibling`
/// says whether a name is a module or package of the module's own package.
pub(crate) fn make_implicit_imports_relative(
  body: &mut ast::Suite,
  is_sibling: &dyn Fn(&str) -> bool,
) {
  if has_absolute_import(body) {
    return;
  }
  suite(body, is_sibling);
}

fn has_absolute_import(body: &[Stmt]) -> bool {
  body.iter().any(|stmt| {
    matches!(stmt, Stmt::ImportFrom(import)
      if import.level == 0
        && import.module.as_ref().is_some_and(|module| module.as_str() == "__future__")
        && import.names.iter().any(|alias| alias.name.as_str() == "absolute_import"))
  })
}

/// The first part of a dotted name: `a` of `a.b`.
fn first_part(name: &str) -> &str {
  name.split('.').next().unwrap_or(name)
}

fn suite(body: &mut ast::Suite, is_sibling: &dyn Fn(&str) -> bool) {
  let needs_split = body.iter().any(|stmt| {
    matches!(stmt, Stmt::Import(import)
      if import.names.iter().any(|alias| relative_alias(alias, is_sibling)))
  });
  if needs_split {
    let stmts: Vec<Stmt> = std::mem::take(body).into_iter().collect();
    let mut rewritten = Vec::with_capacity(stmts.len());
    for stmt in stmts {
      match stmt {
        Stmt::Import(import) => split_import(import, is_sibling, &mut rewritten),
        stmt => rewritten.push(stmt),
      }
    }
    *body = rewritten.into_iter().collect();
  }
  for stmt in body.iter_mut() {
    statement(stmt, is_sibling);
  }
}

/// Whether `import name` in an `import` statement is of a sibling, and can be written
/// `from . import name`: a name without dots. (`import helpers.sub` binds `helpers` and
/// imports `helpers.sub` too, which no single relative import does; it is left as it is.)
fn relative_alias(alias: &ast::Alias, is_sibling: &dyn Fn(&str) -> bool) -> bool {
  let name = alias.name.as_str();
  !name.contains('.') && is_sibling(name)
}

/// `import os, helpers` as `import os` and `from . import helpers`, in order.
fn split_import(import: ast::StmtImport, is_sibling: &dyn Fn(&str) -> bool, out: &mut Vec<Stmt>) {
  let mut absolute = Vec::new();
  let flush = |absolute: &mut Vec<ast::Alias>, out: &mut Vec<Stmt>| {
    if !absolute.is_empty() {
      out.push(Stmt::Import(ast::StmtImport {
        names: std::mem::take(absolute),
        range: import.range,
        is_lazy: import.is_lazy,
        node_index: AtomicNodeIndex::NONE,
      }));
    }
  };
  for alias in import.names.iter().cloned() {
    if relative_alias(&alias, is_sibling) {
      flush(&mut absolute, out);
      out.push(Stmt::ImportFrom(ast::StmtImportFrom {
        module: None,
        names: vec![alias],
        level: 1,
        range: import.range,
        is_lazy: import.is_lazy,
        node_index: AtomicNodeIndex::NONE,
      }));
    } else {
      absolute.push(alias);
    }
  }
  flush(&mut absolute, out);
}

fn statement(stmt: &mut Stmt, is_sibling: &dyn Fn(&str) -> bool) {
  match stmt {
    Stmt::ImportFrom(import) => {
      if import.level == 0
        && let Some(module) = &import.module
        && module.as_str() != "__future__"
        && is_sibling(first_part(module.as_str()))
      {
        import.level = 1;
      }
    }
    Stmt::FunctionDef(def) => suite(&mut def.body, is_sibling),
    Stmt::ClassDef(def) => suite(&mut def.body, is_sibling),
    Stmt::If(branch) => {
      suite(&mut branch.body, is_sibling);
      for clause in &mut branch.elif_else_clauses {
        suite(&mut clause.body, is_sibling);
      }
    }
    Stmt::For(stmt) => {
      suite(&mut stmt.body, is_sibling);
      suite(&mut stmt.orelse, is_sibling);
    }
    Stmt::While(stmt) => {
      suite(&mut stmt.body, is_sibling);
      suite(&mut stmt.orelse, is_sibling);
    }
    Stmt::With(stmt) => suite(&mut stmt.body, is_sibling),
    Stmt::Try(stmt) => {
      suite(&mut stmt.body, is_sibling);
      for handler in &mut stmt.handlers {
        let ast::ExceptHandler::ExceptHandler(handler) = handler;
        suite(&mut handler.body, is_sibling);
      }
      suite(&mut stmt.orelse, is_sibling);
      suite(&mut stmt.finalbody, is_sibling);
    }
    Stmt::Match(stmt) => {
      for case in &mut stmt.cases {
        suite(&mut case.body, is_sibling);
      }
    }
    _ => {}
  }
}
