//! Names nothing binds, and names imported from a project module that does not define them.
//!
//! Which names a file binds and reads is worked out from its syntax when it is lowered (see
//! `hir::NameFacts`). What is left for here is what needs the other files: names a star import
//! brings in, submodules of a package, names other files add to the builtins, and what a
//! project module defines for another to import.

use std::collections::HashSet;

use diagnostics::Diagnostic;

use super::TyCheck;

impl TyCheck<'_> {
  /// Reports, in every file, a read of a name that nothing binds, and an import of a name
  /// that the project module it is imported from does not define. Both raise when they run.
  pub(super) fn check_names(&mut self) {
    let modules = self.modules;
    // Names any file adds to the builtins, or may set on a module from outside it.
    let added: HashSet<&str> = modules
      .iter()
      .flat_map(|module| module.names.builtins_added.iter().map(String::as_str))
      .collect();
    let assigned: HashSet<&str> = modules
      .iter()
      .flat_map(|module| module.assigned_attributes.iter().map(String::as_str))
      .collect();
    for id in 0..modules.len() {
      let module = &modules[id];
      let mut found = Vec::new();
      // A star import from outside the project may bring in any name.
      if let Some(starred) = self.star_names(id, &mut Vec::new()) {
        let package = self.index.is_package(id).then(|| self.index.name(id));
        for (name, range) in &module.names.unresolved {
          let submodule =
            package.is_some_and(|package| self.index.contains(&format!("{package}.{name}")));
          if added.contains(name.as_str()) || starred.contains(name) || submodule {
            continue;
          }
          found.push(Diagnostic::error(
            "name::undefined",
            format!("`{name}` is not defined"),
            *range,
          ));
        }
      }
      for import in &module.names.from_imports {
        let Some(source) = self
          .index
          .resolve(id, import.level, import.module.as_deref())
        else {
          continue;
        };
        let Some(target) = self.index.module(&source) else {
          continue;
        };
        let name = &import.name;
        let submodule = self.index.contains(&format!("{source}.{name}"));
        if submodule || assigned.contains(name.as_str()) || self.provides(target, name) {
          continue;
        }
        found.push(Diagnostic::error(
          "import::missing-name",
          format!("`{source}` does not define `{name}`"),
          import.range,
        ));
      }
      for diagnostic in found {
        self.diagnostics[id].push(diagnostic);
      }
    }
  }

  /// The names the star imports of module `id` bring in, following star imports of star
  /// imports. `None` if one of them brings in names that are not known: from outside the
  /// project, or from a module that binds names in ways not written as bindings.
  fn star_names(&self, id: usize, seen: &mut Vec<usize>) -> Option<HashSet<String>> {
    seen.push(id);
    let mut names = HashSet::new();
    for (level, module) in &self.modules[id].names.star_imports {
      let source = self.index.resolve(id, *level, module.as_deref())?;
      let target = self.index.module(&source)?;
      if seen.contains(&target) {
        continue;
      }
      if self.modules[target].names.dynamic {
        return None;
      }
      names.extend(self.modules[target].names.module_names.iter().cloned());
      names.extend(self.star_names(target, seen)?);
    }
    Some(names)
  }

  /// Whether module `target` defines `name` for another to import, or may.
  fn provides(&self, target: usize, name: &str) -> bool {
    let facts = &self.modules[target].names;
    let has = |name: &str| facts.module_names.iter().any(|bound| bound == name);
    facts.dynamic
      // Asked for any name it does not have.
      || has("__getattr__")
      || has(name)
      || (name.starts_with("__") && name.ends_with("__"))
      || self
        .star_names(target, &mut Vec::new())
        .is_none_or(|starred| starred.contains(name))
  }
}
