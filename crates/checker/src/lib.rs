//! Everything duckproof says of a project: what inference finds (`tycheck`), then what the lints
//! make of it ([`lints`]), less what the code asks not to be reported.

mod lints;

use diagnostics::{DiagnosticBundle, Rule};
use indexmap::IndexMap;
use tycheck::{Project, PythonVersion, Signature, SourceFile, Ty, newest_python};

pub struct CheckResult {
  /// Every finding, less what the file asks not to be reported.
  pub diagnostics: DiagnosticBundle,
  /// How many findings that was.
  pub ignored: usize,
  /// Types of the module-level bindings, in definition order.
  pub globals: IndexMap<String, Ty>,
  /// Inferred signature of every function and method, in source order.
  pub signatures: Vec<Signature>,
}

/// Checks the files of a project together, following the imports between them. Returns one
/// result per file, in the order given.
pub fn check_project(files: &[SourceFile<'_>]) -> Vec<CheckResult> {
  check_project_for(files, newest_python())
}

/// As [`check_project`], for code that is to run on version `python` of Python.
pub fn check_project_for(files: &[SourceFile<'_>], python: PythonVersion) -> Vec<CheckResult> {
  if files.is_empty() {
    return Vec::new();
  }
  let project = Project::read(files, python);
  let analysis = project.analyze();
  let linted = lints::run(&analysis);
  analysis
    .finish()
    .into_iter()
    .zip(linted)
    .zip(files.iter().zip(project.modules()))
    .map(|((inferred, linted), (file, module))| {
      let mut diagnostics = inferred.findings;
      // What a lint proves is not said again as likely, of the object and the attribute together.
      let proven: Vec<_> = linted
        .items
        .iter()
        .filter(|item| item.rule == Rule::UnsetAttribute)
        .map(|item| item.span)
        .collect();
      diagnostics.items.retain(|item| {
        item.rule != Rule::MaybeMissingAttribute
          || !proven.iter().any(|span| item.span.end() == span.end())
      });
      diagnostics.extend(linted);
      let ignored = diagnostics.ignore(&module.ignores, file.source, !module.has_syntax_errors)
        + diagnostics.ignore_types(&module.type_ignores, file.source);
      CheckResult {
        diagnostics,
        ignored,
        globals: inferred.globals.into_iter().collect(),
        signatures: inferred.signatures,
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
