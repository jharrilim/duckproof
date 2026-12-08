//! `importlib`, `imp` and `runpy`: what imports a module by a name worked out as the program
//! runs (`importlib.import_module(name)`), and the builtin `__import__` alike.
//!
//! Such an import may run any module of the project that has not run yet, which is how plugins
//! are loaded: each fills a registry of a module that has (`REGISTRY["name"] = Plugin`). Which
//! module runs is not followed, so the objects the modules that have run hold may have been
//! changed by it: given up on, as if handed to code that is not followed. What a module's names
//! are bound to is kept: a plugin rarely binds another module's names.

use super::TyCheck;

/// The functions of a library that import a module by name, or run one as a script.
pub(in crate::infer) const IMPORT_BY_NAME: &[&str] = &[
  "importlib.import_module",
  "importlib.__import__",
  "importlib.reload",
  "imp.load_source",
  "imp.load_module",
  "imp.reload",
  "runpy.run_module",
  "runpy.run_path",
];

impl TyCheck<'_> {
  /// A module of the project may have been imported here by a name that is not known. If one
  /// has not run yet, it may run now, and change the objects the modules that have run hold:
  /// they are given up on.
  pub(in crate::infer) fn imported_by_name(&mut self) {
    let modules = self.index.paths.len();
    if (0..modules).all(|module| self.scope.has_run(module)) {
      return;
    }
    let mut held = Vec::new();
    for module in 0..modules {
      self.scope.module_objects(module, &mut held);
    }
    crate::heap::giving_up_for(
      "held by a module, when a module of the project may have been imported by a name not known",
      || {
        crate::heap::giving_up_unless_said("handed to code that is not followed", || {
          self.escape_all(&held)
        })
      },
    );
  }
}
