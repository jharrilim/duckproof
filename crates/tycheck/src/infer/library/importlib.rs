//! `importlib`, `imp` and `runpy`: what imports a module by a name worked out as the program
//! runs (`importlib.import_module(name)`), and the builtin `__import__` alike.
//!
//! Such an import may run any module of the project that has not run yet, which is how plugins
//! are loaded: each fills a registry of a module that has (`REGISTRY["name"] = Plugin`). Which
//! module runs is not followed, so the objects the modules that have run hold may have been
//! changed by it: given up on, as if handed to code that is not followed. What a module's names
//! are bound to is kept: a plugin rarely binds another module's names.

use super::TyCheck;
use crate::ty::Ty;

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
  /// `importlib.import_module(name, package)`, `__import__(name)` and the like, where the
  /// name is known (`package` too, for a relative one): imported as `import name` would
  /// import it, running it here if this is where it is first imported, and given back. `None`
  /// for a relative name without a package known, or one that reaches above it.
  pub(in crate::infer) fn import_named(&mut self, name: &str, package: Option<&str>) -> Option<Ty> {
    let dots = name.chars().take_while(|char| *char == '.').count();
    let name = match dots {
      0 => name.to_string(),
      _ => {
        let mut parts: Vec<&str> = package?.split('.').collect();
        if dots > parts.len() {
          return None;
        }
        parts.truncate(parts.len() + 1 - dots);
        let rest = &name[dots..];
        if !rest.is_empty() {
          parts.push(rest);
        }
        parts.join(".")
      }
    };
    if name.is_empty() {
      return None;
    }
    // Its body raised: so does the call.
    if self.load_module(&name) {
      return Some(Ty::Never);
    }
    Some(self.module_value(&name))
  }

  /// A module of the project may have been imported here by a name that is not known (5.3):
  /// one that has not run in any program yet is run first, as importing it would run it (see
  /// `TyCheck::run_modules_not_run`), and then what any of them may change is given up on.
  pub(in crate::infer) fn imported_by_name(&mut self) {
    // In one of those runs, what the modules run so far changed may be changed again. Those
    // not run yet are what this import is made for; what they change is given up on after.
    if self.speculating > 0 {
      self.forget_changed_elsewhere();
      return;
    }
    self.run_modules_not_run();
    self.imported_by_name_as_run();
  }

  /// A module of the project may have been imported here by a name that is not known. If one
  /// has not run yet, and could not be run here, it may run now, and change the objects the
  /// modules that have run hold: they are given up on.
  pub(in crate::infer) fn imported_by_name_as_run(&mut self) {
    let modules = self.index.paths.len();
    // One that ran in an earlier program, and not in this one, may be imported here, and do
    // again what it did there.
    self.forget_changed_elsewhere();
    // A file that ran as a program of its own, or whose import raised, may run here, and give
    // classes again what it gave them.
    let given: Vec<(usize, String)> = self
      .run_again_class_writes
      .keys()
      .chain(self.script_runs.values().flat_map(|run| &run.class_writes))
      .filter(|(class, attr)| self.scope.class_attr(*class, attr) != Some(&Ty::External))
      .cloned()
      .collect();
    if !given.is_empty() {
      crate::heap::giving_up_for(
        "given by a module that may run again, imported by a name not known",
        || {
          for (class, attr) in &given {
            self.class_attr_unknown_here(*class, attr);
          }
        },
      );
    }
    // And write again in module variables what it wrote there.
    let written: Vec<(usize, String)> = self
      .run_again_module_writes
      .keys()
      .chain(self.script_runs.values().flat_map(|run| &run.module_writes))
      .filter(|(module, name)| {
        self.scope.has_run(*module)
          && self
            .scope
            .module_variable(*module, name)
            .is_some_and(|value| *value != Ty::External)
      })
      .cloned()
      .collect();
    for (module, name) in written {
      self.scope.set_module_variable(module, &name, Ty::External);
    }
    // And do again what it did to functions and classes.
    let did: Vec<std::rc::Rc<crate::infer::imports::RunDid>> = self
      .run_again_did
      .iter()
      .chain(self.script_runs.values().map(|run| &run.did))
      .cloned()
      .collect();
    for did in &did {
      self.do_again(&did.functions, &did.classes, &did.assigned);
    }
    // And change again what closures close over.
    let closures: Vec<u32> = self
      .run_again_closures
      .keys()
      .chain(self.script_runs.values().flat_map(|run| &run.closures))
      .copied()
      .collect();
    for activation in closures {
      self.scope.forget_closed(activation);
    }
    // One whose import raised has run, and not been imported: it may run again, as it did.
    if (0..modules).all(|module| {
      self.scope.has_run(module)
        || self.failed_imports.contains(&module)
        || self.unseen_runs.contains(&module)
    }) {
      // A file that ran as a program of its own has not run in this one: run here, it may
      // change again what it changed there. So may one whose import raised. What it changes
      // is not known after; what it does with anything else is what it did, as for a module
      // that ran elsewhere (see `TyCheck::forget_changed_elsewhere`).
      let changed: Vec<crate::ty::ObjectRef> = self
        .run_again_changes
        .keys()
        .chain(self.script_runs.values().flat_map(|run| &run.changes))
        .filter(|object| !self.scope.heap.is_lost(**object))
        .copied()
        .collect();
      if !changed.is_empty() {
        crate::heap::giving_up_for(
          "changed by a module that may run again, imported by a name not known",
          || {
            for object in changed {
              self.scope.heap.forget(object);
            }
          },
        );
      }
      return;
    }
    let mut held = Vec::new();
    let mut bare = Vec::new();
    for module in 0..modules {
      self.scope.module_objects(module, &mut held, &mut bare);
    }
    for function in bare {
      self.functions[function].attrs_lost = true;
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
