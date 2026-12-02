//! Type checking for Python built on duckstruct's ideas: values as types, and structural "duck
//! constraints" inferred for unannotated parameters from how a function uses them.

mod heap;
mod infer;
mod project;
mod scope;
mod signature;
mod stubs;
mod ty;

use diagnostics::DiagnosticBundle;
use indexmap::IndexMap;

pub use infer::TyCheck;
pub use project::ProjectIndex;
pub use signature::{Signature, SignatureParam};
pub use stubs::{PythonVersion, newest_python};
pub use ty::{ClassId, DuckAttr, FuncId, Ty};

/// One file to check.
pub struct SourceFile<'a> {
  /// Its path, which decides its module name; see [`ProjectIndex::new`].
  pub path: &'a str,
  pub source: &'a str,
}

pub struct CheckResult {
  /// Syntax and type diagnostics.
  pub diagnostics: DiagnosticBundle,
  /// Types of the module-level bindings, in definition order.
  pub globals: IndexMap<String, Ty>,
  /// Inferred signature of every function and method, in source order.
  pub signatures: Vec<Signature>,
}

/// Parses, lowers and type checks the files of a project together, following the imports
/// between them. Returns one result per file, in the order given.
pub fn check_project(files: &[SourceFile<'_>]) -> Vec<CheckResult> {
  check_project_for(files, newest_python())
}

/// As [`check_project`], for code that is to run on version `python` of Python.
pub fn check_project_for(files: &[SourceFile<'_>], python: PythonVersion) -> Vec<CheckResult> {
  if files.is_empty() {
    return Vec::new();
  }
  let paths: Vec<&str> = files.iter().map(|file| file.path).collect();
  let index = ProjectIndex::new(&paths);
  let (modules, syntax): (Vec<_>, Vec<_>) =
    files.iter().map(|file| hir::lower(file.source)).unzip();

  let mut tycheck = TyCheck::new(&modules, &index);
  tycheck.python = python;
  tycheck.infer();

  let globals: Vec<_> = (0..modules.len()).map(|id| tycheck.globals(id)).collect();
  let per_module = syntax
    .into_iter()
    .zip(tycheck.diagnostics)
    .zip(tycheck.signatures)
    .zip(globals);
  per_module
    .map(|(((mut diagnostics, types), mut signatures), globals)| {
      diagnostics.extend(types);
      signatures.sort_by_key(|signature| signature.span.start());
      CheckResult {
        diagnostics,
        globals,
        signatures,
      }
    })
    .collect()
}

/// Checks one module on its own.
pub fn check_source(source: &str) -> CheckResult {
  let file = SourceFile {
    path: "module.py",
    source,
  };
  check_project(&[file]).pop().expect("one result per file")
}
