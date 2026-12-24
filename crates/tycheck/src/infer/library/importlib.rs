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

/// The modules of the project an import by a name not known may import: those whose name
/// starts and ends as what is known of the name does, and the packages above them, which
/// importing them imports too (5.3, 5.4). `None` for any of them.
pub(in crate::infer) type Reach = Option<std::rc::Rc<crate::hash::HashSet<usize>>>;

/// What a value may be: each member of a union, or the value itself.
fn members(ty: &Ty) -> Vec<Ty> {
  match ty {
    Ty::Union(members) => members.to_vec(),
    other => vec![other.clone()],
  }
}

/// Whether module `id` is one an import that reaches `reach` may import.
pub(in crate::infer) fn reaches(reach: &Reach, id: usize) -> bool {
  reach.as_ref().is_none_or(|reach| reach.contains(&id))
}

impl TyCheck<'_> {
  /// The modules `importlib.import_module(name, package)` and the like (`stub`) may import,
  /// from what is known of the name they are given (see `Reach`).
  pub(in crate::infer) fn reach_of_import(&self, stub: &str, args: &[Ty], keywords: &[(String, Ty)]) -> Reach {
    let keyword = |name: &str| keywords.iter().find(|(keyword, _)| keyword == name).map(|(_, ty)| ty);
    let (name, package) = match stub {
      "importlib.import_module" => (args.first().or_else(|| keyword("name"))?, args.get(1).or_else(|| keyword("package"))),
      "importlib.__import__" if args.len() <= 4 && keyword("level").is_none() => (args.first().or_else(|| keyword("name"))?, None),
      "runpy.run_module" => (args.first().or_else(|| keyword("mod_name"))?, None),
      "importlib.reload" | "imp.reload" => {
        let mut reach = crate::hash::HashSet::default();
        for member in members(&self.load(args.first()?)) {
          let Ty::Module(name) = member else {
            return None;
          };
          reach.insert(self.index.module(&name)?);
        }
        return Some(std::rc::Rc::new(reach));
      }
      _ => return None,
    };
    // A name taken on trust from an annotation is not known; the text an f-string or a format
    // writes out around it is.
    let declared = self.scope.heap.is_declared(name);
    let package = match package.map(|package| self.load(package)) {
      Some(Ty::Str(Some(package))) => Some(package),
      _ => None,
    };
    let mut patterns = Vec::new();
    for member in members(&self.load(name)) {
      let (start, end, whole) = member.str_ends()?;
      if declared && whole {
        return None;
      }
      let dots = start.chars().take_while(|char| *char == '.').count();
      let start = match dots {
        0 => start.to_string(),
        // Relative: in the package it is resolved against.
        _ => {
          let mut parts: Vec<&str> = package.as_deref()?.split('.').collect();
          if dots > parts.len() {
            return None;
          }
          parts.truncate(parts.len() + 1 - dots);
          let rest = &start[dots..];
          if !rest.is_empty() {
            parts.push(rest);
          }
          parts.join(".")
        }
      };
      // Nothing known of how it starts, nor of how it ends: it may be any. With a package, a
      // name not known to start otherwise may be relative to it, which is not looked for.
      if (start.is_empty() && end.is_empty()) || (start.is_empty() && package.is_some()) {
        return None;
      }
      patterns.push((start, if whole && dots == 0 { None } else { Some(end.to_string()) }));
    }
    let mut reach = crate::hash::HashSet::default();
    for id in 0..self.modules.len() {
      let module = self.index.name(id);
      let matched = patterns.iter().any(|(start, end)| match end {
        None => module == start,
        Some(end) => module.starts_with(start.as_str()) && module.ends_with(end.as_str()),
      });
      if !matched {
        continue;
      }
      reach.insert(id);
      // And the packages above it.
      let mut package = module;
      while let Some((above, _)) = package.rsplit_once('.') {
        if let Some(above) = self.index.module(above) {
          reach.insert(above);
        }
        package = above;
      }
    }
    Some(std::rc::Rc::new(reach))
  }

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
  pub(in crate::infer) fn imported_by_name(&mut self, reach: &Reach) {
    self.imports.by_unknown_name += 1;
    // In one of those runs, what the modules run so far changed may be changed again. Those
    // not run yet are what this import is made for; what they change is given up on after.
    if self.speculating > 0 {
      self.forget_changed_elsewhere(reach);
      return;
    }
    self.run_modules_not_run(reach);
    self.imported_by_name_as_run(reach);
  }

  /// A module of the project may have been imported here by a name that is not known. If one
  /// has not run yet, and could not be run here, it may run now, and change the objects the
  /// modules that have run hold: they are given up on.
  pub(in crate::infer) fn imported_by_name_as_run(&mut self, reach: &Reach) {
    let modules = self.index.paths.len();
    // One that ran in an earlier program, and not in this one, may be imported here, and do
    // again what it did there.
    self.forget_changed_elsewhere(reach);
    // A file that ran as a program of its own, or whose import raised, may run here, and give
    // classes again what it gave them.
    let given: Vec<(usize, String)> = self
      .run_again
      .class_writes
      .keys()
      .chain(self.programs.script_runs.iter().filter(|(id, _)| reaches(reach, **id)).flat_map(|(_, run)| &run.class_writes))
      .filter(|(class, attr)| self.scope.class_attr(*class, attr) != Some(&Ty::External))
      .cloned()
      .collect();
    if !given.is_empty() {
      crate::heap::giving_up_for(
        "given by a module that may run again, imported by a name not known",
        || {
          for (class, attr) in &given {
            self.class_attr_written_again(*class, attr);
          }
        },
      );
    }
    // And write again in module variables what it wrote there.
    let written: Vec<(usize, String)> = self
      .run_again
      .module_writes
      .keys()
      .chain(self.programs.script_runs.iter().filter(|(id, _)| reaches(reach, **id)).flat_map(|(_, run)| &run.module_writes))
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
      .run_again
      .did
      .iter()
      .chain(self.programs.script_runs.iter().filter(|(id, _)| reaches(reach, **id)).map(|(_, run)| &run.did))
      .cloned()
      .collect();
    for did in &did {
      self.do_again(&did.functions, &did.classes, &did.assigned);
    }
    // And change again what closures close over.
    let closures: Vec<u32> = self
      .run_again
      .closures
      .keys()
      .chain(self.programs.script_runs.iter().filter(|(id, _)| reaches(reach, **id)).flat_map(|(_, run)| &run.closures))
      .copied()
      .collect();
    for activation in closures {
      self.scope.forget_closed(activation);
    }
    // One whose import raised has run, and not been imported: it may run again, as it did.
    if (0..modules).all(|module| {
      !reaches(reach, module)
        || self.scope.has_run(module)
        || self.imports.failed.contains(&module)
        || self.imports.unseen_runs.contains(&module)
    }) {
      // A file that ran as a program of its own has not run in this one: run here, it may
      // change again what it changed there. So may one whose import raised. What it changes
      // is not known after; what it does with anything else is what it did, as for a module
      // that ran elsewhere (see `TyCheck::forget_changed_elsewhere`).
      let changed: Vec<crate::ty::ObjectRef> = self
        .run_again
        .changes
        .keys()
        .chain(self.programs.script_runs.iter().filter(|(id, _)| reaches(reach, **id)).flat_map(|(_, run)| &run.changes))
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
