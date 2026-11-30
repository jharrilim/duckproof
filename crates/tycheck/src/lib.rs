//! Type checking for Python built on duckstruct's ideas: values as types, and structural "duck
//! constraints" inferred for unannotated parameters from how a function uses them.

mod infer;
mod scope;
mod ty;

use diagnostics::DiagnosticBundle;
use indexmap::IndexMap;

pub use infer::TyCheck;
pub use ty::{ClassId, FuncId, Ty};

pub struct CheckResult {
  /// Syntax and type diagnostics.
  pub diagnostics: DiagnosticBundle,
  /// Types of the module-level bindings, in definition order.
  pub globals: IndexMap<String, Ty>,
}

/// Parses, lowers and type checks one module.
pub fn check_source(source: &str) -> CheckResult {
  let (module, mut diagnostics) = hir::lower(source);
  let mut tycheck = TyCheck::new(&module);
  tycheck.infer();
  let globals = tycheck.globals().clone();
  diagnostics.extend(tycheck.diagnostics);
  CheckResult {
    diagnostics,
    globals,
  }
}
