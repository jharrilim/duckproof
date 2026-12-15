//! Type checking for Python built on duckstruct's ideas: values as types, and structural "duck
//! constraints" inferred for unannotated parameters from how a function uses them.

mod hash;
mod heap;
mod infer;
mod project;
mod scope;
mod signature;
mod stubs;
mod ty;

use diagnostics::DiagnosticBundle;
use crate::hash::IndexMap;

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
  /// Syntax and type diagnostics, less what the file asks not to be reported.
  pub diagnostics: DiagnosticBundle,
  /// How many findings that was.
  pub ignored: usize,
  /// Types of the module-level bindings, in definition order.
  pub globals: IndexMap<String, Ty>,
  /// Inferred signature of every function and method, in source order.
  pub signatures: Vec<Signature>,
}

/// Records, for the checks run on this thread from now on, why each object that is given up on
/// was, so that `reveal_type` can say (see `duckproof check --why`).
pub fn set_explaining(on: bool) {
  heap::set_explaining(on);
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
  let (mut modules, mut syntax): (Vec<_>, Vec<_>) =
    files.iter().map(|file| hir::lower(file.source)).unzip();
  // Python 2 code: all of it when the code is to run on Python 2, and otherwise the Python 2
  // files and the other modules of the package directory each is in, which run with it (not
  // the packages around it or beside it: a Python 3 library may keep a Python 2 shim, or a
  // legacy tool, in a corner). Its imports that do not say they are relative may be. It runs
  // on Python 2, whose standard library is not the one typeshed's stubs describe: nothing
  // that rests on them is said, as of a branch only Python 2 takes.
  let package = |id: usize| {
    let name = index.name(id);
    match name.rsplit_once('.') {
      Some((package, _)) if !index.is_package(id) => package,
      _ => name,
    }
  };
  let python2_packages: crate::hash::HashSet<&str> = (0..modules.len())
    .filter(|&id| modules[id].python2)
    .map(package)
    .collect();
  for (id, file) in files.iter().enumerate() {
    if python.0 < 3 || python2_packages.contains(package(id)) {
      // In a file that is Python 3 as well, `import json` beside a `json.py` is taken to
      // mean the standard library's: the file may be one that runs on Python 3.
      let own = python.0 < 3 || modules[id].python2;
      let is_sibling = |name: &str| {
        index.has_sibling(id, name) && (own || crate::stubs::module_versions(name).is_none())
      };
      if modules[id]
        .imports
        .iter()
        .any(|import| import.level == 0 && import_names_sibling(import, &is_sibling))
      {
        (modules[id], syntax[id]) = hir::lower_with_siblings(file.source, &is_sibling);
      }
      let whole_file = diagnostics::TextRange::up_to(diagnostics::TextSize::of(file.source));
      modules[id].names.py2_only.push(whole_file);
    }
  }

  // `sys.modules["app"]` in `app.py` is `sys.modules[__name__]`.
  for (id, module) in modules.iter_mut().enumerate() {
    if module
      .names
      .sys_modules_keys
      .iter()
      .any(|key| key == index.name(id))
    {
      module.names.binds_unseen = true;
    }
  }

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
    .zip(files.iter().zip(&modules))
    .map(|((((mut diagnostics, types), mut signatures), globals), (file, module))| {
      diagnostics.extend(types);
      let ignored = diagnostics.ignore(&module.ignores, file.source, !module.has_syntax_errors);
      signatures.sort_by_key(|signature| signature.span.start());
      CheckResult {
        diagnostics,
        ignored,
        globals,
        signatures,
      }
    })
    .collect()
}

/// Whether `import` (an `import` or `from ... import` without dots) names a module of the
/// importing module's own package, `is_sibling` says.
fn import_names_sibling(import: &hir::ModuleImport, is_sibling: &dyn Fn(&str) -> bool) -> bool {
  import.module.as_deref().is_some_and(|module| {
    module != "__future__" && is_sibling(module.split('.').next().unwrap_or(module))
  })
}

/// Checks one module on its own.
pub fn check_source(source: &str) -> CheckResult {
  let file = SourceFile {
    path: "module.py",
    source,
  };
  check_project(&[file]).pop().expect("one result per file")
}
