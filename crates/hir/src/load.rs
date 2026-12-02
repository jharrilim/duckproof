//! What a module certainly does when it is first imported, in order: the imports it runs, the
//! names it binds, and the attributes of other names it reads. Enough to replay the order in
//! which a program's modules run, and find where one reads from another that has not finished.

use diagnostics::{Ranged, TextRange};
use ruff_python_ast::visitor::{self, Visitor};
use ruff_python_ast::{self as ast, ExprContext};

use crate::binds::bound_names;

/// One step of running a module's body. Only what certainly runs is a step, apart from
/// bindings: an import in an `if` or `try` may not run, but a name bound anywhere in one may
/// have been.
#[derive(Debug)]
pub enum LoadStep {
  /// `import a.b`, or `import a.b as c` (`asname`).
  Import {
    module: String,
    asname: Option<String>,
    range: TextRange,
  },
  /// `from <level dots><module> import ...`: each name, with its `as` name and where it is
  /// written. `*` is a name like any other.
  ImportFrom {
    level: u32,
    module: Option<String>,
    names: Vec<(String, Option<String>, TextRange)>,
  },
  /// Names that may be bound here.
  Binds(Vec<String>),
  /// `base.attr` is read, `base` being a name of the module.
  Read {
    base: String,
    attr: String,
    range: TextRange,
  },
  /// `base.attr = ...`: what `base` holds is given the attribute.
  Store { base: String, attr: String },
}

/// The steps of running `body`, a module's.
pub(crate) fn load_steps(body: &[ast::Stmt]) -> Vec<LoadStep> {
  let mut steps = Vec::new();
  for stmt in body {
    module_stmt(stmt, &mut steps);
  }
  steps
}

fn module_stmt(stmt: &ast::Stmt, steps: &mut Vec<LoadStep>) {
  match stmt {
    // `lazy import x`: the module runs when the name is first used, not here.
    ast::Stmt::Import(import) if import.is_lazy => {
      steps.push(LoadStep::Binds(bound_names(stmt).0));
    }
    ast::Stmt::ImportFrom(import) if import.is_lazy => {
      steps.push(LoadStep::Binds(bound_names(stmt).0));
    }
    // What a `type` statement says is worked out when it is asked for, not here.
    ast::Stmt::TypeAlias(_) => {
      steps.push(LoadStep::Binds(bound_names(stmt).0));
    }
    ast::Stmt::Import(import) => {
      for alias in &import.names {
        steps.push(LoadStep::Import {
          module: alias.name.as_str().to_string(),
          asname: alias.asname.as_ref().map(|name| name.as_str().to_string()),
          range: alias.name.range(),
        });
      }
    }
    ast::Stmt::ImportFrom(import) => steps.push(LoadStep::ImportFrom {
      level: import.level,
      module: import
        .module
        .as_ref()
        .map(|module| module.as_str().to_string()),
      names: import
        .names
        .iter()
        .map(|alias| {
          (
            alias.name.as_str().to_string(),
            alias.asname.as_ref().map(|name| name.as_str().to_string()),
            alias.name.range(),
          )
        })
        .collect(),
    }),
    ast::Stmt::FunctionDef(def) => {
      let mut reads = Reads::default();
      reads.definition(def);
      steps.extend(reads.found);
      steps.push(LoadStep::Binds(vec![def.name.as_str().to_string()]));
    }
    ast::Stmt::ClassDef(def) => {
      steps.extend(class_reads(def));
      steps.push(LoadStep::Binds(vec![def.name.as_str().to_string()]));
    }
    // May not run, or not all of it: only what it may bind.
    ast::Stmt::If(_)
    | ast::Stmt::For(_)
    | ast::Stmt::While(_)
    | ast::Stmt::Try(_)
    | ast::Stmt::With(_)
    | ast::Stmt::Match(_) => {
      steps.push(LoadStep::Binds(bound_names(stmt).0));
    }
    _ => {
      let mut reads = Reads::default();
      reads.visit_stmt(stmt);
      steps.extend(reads.found);
      let bound = bound_names(stmt).0;
      if !bound.is_empty() {
        steps.push(LoadStep::Binds(bound));
      }
    }
  }
}

/// What defining class `def` reads: its decorators and bases, then what its body reads as it
/// runs.
fn class_reads(def: &ast::StmtClassDef) -> Vec<LoadStep> {
  let mut reads = Reads::default();
  // A name the class body binds is the class's there, not the module's.
  let own = crate::binds::class_local_names(def, false);
  for decorator in &def.decorator_list {
    reads.visit_expr(&decorator.expression);
  }
  if let Some(arguments) = &def.arguments {
    for base in arguments.args.iter() {
      reads.visit_expr(base);
    }
    for keyword in arguments.keywords.iter() {
      reads.visit_expr(&keyword.value);
    }
  }
  for stmt in &def.body {
    match stmt {
      ast::Stmt::FunctionDef(method) => reads.definition(method),
      ast::Stmt::ClassDef(nested) => reads.found.extend(class_reads(nested)),
      // Imports and statements that may not run are left out; what the body binds is the
      // class's, not the module's.
      ast::Stmt::Import(_)
      | ast::Stmt::ImportFrom(_)
      | ast::Stmt::If(_)
      | ast::Stmt::For(_)
      | ast::Stmt::While(_)
      | ast::Stmt::Try(_)
      | ast::Stmt::With(_)
      | ast::Stmt::Match(_) => {}
      stmt => reads.visit_stmt(stmt),
    }
  }
  reads.found.retain(|step| match step {
    LoadStep::Read { base, .. } | LoadStep::Store { base, .. } => own.binary_search(base).is_err(),
    _ => true,
  });
  reads.found
}

/// The `name.attr` reads in what certainly runs of a statement or expression: not in the
/// branches of a conditional expression, past the first operand of `and` and `or`, in a
/// lambda's body, a comprehension, or an annotation.
#[derive(Default)]
struct Reads {
  found: Vec<LoadStep>,
}

impl Reads {
  /// What defining function `def` reads: its decorators and its defaults.
  fn definition(&mut self, def: &ast::StmtFunctionDef) {
    for decorator in &def.decorator_list {
      self.visit_expr(&decorator.expression);
    }
    for parameter in def.parameters.iter_non_variadic_params() {
      if let Some(default) = &parameter.default {
        self.visit_expr(default);
      }
    }
  }
}

impl<'a> Visitor<'a> for Reads {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      ast::Stmt::AnnAssign(assign) => {
        if let Some(value) = &assign.value {
          self.visit_expr(value);
        }
        self.visit_expr(&assign.target);
      }
      ast::Stmt::FunctionDef(_) | ast::Stmt::ClassDef(_) => {}
      _ => visitor::walk_stmt(self, stmt),
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Attribute(attribute) => {
        if let ast::Expr::Name(base) = &*attribute.value {
          let base = base.id.as_str().to_string();
          let attr = attribute.attr.as_str().to_string();
          match attribute.ctx {
            ExprContext::Load => self.found.push(LoadStep::Read {
              base,
              attr,
              range: attribute.attr.range(),
            }),
            ExprContext::Store => self.found.push(LoadStep::Store { base, attr }),
            _ => {}
          }
        }
        self.visit_expr(&attribute.value);
      }
      ast::Expr::If(conditional) => self.visit_expr(&conditional.test),
      ast::Expr::BoolOp(boolop) => {
        if let Some(first) = boolop.values.first() {
          self.visit_expr(first);
        }
      }
      ast::Expr::Lambda(_)
      | ast::Expr::ListComp(_)
      | ast::Expr::SetComp(_)
      | ast::Expr::DictComp(_)
      | ast::Expr::Generator(_) => {}
      _ => visitor::walk_expr(self, expr),
    }
  }
}
