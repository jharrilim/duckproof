//! `import` statements. A module of the project is run the first time something imports it, as
//! Python does; anything outside the project is `Unknown`.

use hir::ImportAlias;

use super::{FnCtx, ModuleState, TyCheck};
use crate::ty::Ty;

impl<'m> TyCheck<'m> {
  /// Checks every module that nothing has imported yet.
  pub fn infer(&mut self) {
    for id in 0..self.modules.len() {
      if self.states[id] == ModuleState::NotStarted {
        self.run_module(id);
      }
    }
  }

  /// Runs the body of module `id`, from the module level of whatever is importing it.
  fn run_module(&mut self, id: usize) {
    self.states[id] = ModuleState::Running;
    let importer = (self.module, self.current);
    let fn_stack = std::mem::take(&mut self.fn_stack);
    let loop_exits = std::mem::take(&mut self.loop_exits);
    let qualname = std::mem::take(&mut self.qualname);
    let importer_frame = self.scope.switch_module(id);

    self.module = &self.modules[id];
    self.current = id;
    self.fn_stack.push(FnCtx::default());
    let module = self.module;
    self.infer_block(&module.body);

    self.scope.switch_module(importer_frame);
    (self.module, self.current) = importer;
    self.fn_stack = fn_stack;
    self.loop_exits = loop_exits;
    self.qualname = qualname;
    self.states[id] = ModuleState::Done;
  }

  /// Makes sure module `name` and the packages it is in have been run, if they are part of the
  /// project and this is a point where a module can be run.
  fn load(&mut self, name: &str) {
    // Only an import at module level, on the pass that reports, runs a module. Elsewhere (in a
    // function, in a loop's silent passes) its diagnostics would be lost or repeated; it is
    // then run when the checker reaches it, and unknown until it has been.
    let can_run = self.fn_stack.len() == 1
      && self.call_depth == 0
      && self.quiet == 0
      && self.scope.at_module_level();
    if !can_run {
      return;
    }
    let mut prefix = String::new();
    for part in name.split('.') {
      if !prefix.is_empty() {
        prefix.push('.');
      }
      prefix.push_str(part);
      if let Some(id) = self.index.module(&prefix)
        && self.states[id] == ModuleState::NotStarted
      {
        self.run_module(id);
      }
    }
  }

  /// The value of the module or package `name`: `Unknown` unless it is part of the project.
  fn module_value(&self, name: &str) -> Ty {
    if self.index.contains(name) {
      Ty::Module(name.to_string())
    } else {
      Ty::Unknown
    }
  }

  /// The type of `module.attr` for the project module or package `module`.
  pub(super) fn module_attribute(&self, module: &str, attr: &str) -> Ty {
    let variable = self
      .index
      .module(module)
      .filter(|id| self.states[*id] != ModuleState::NotStarted)
      .and_then(|id| self.scope.module_variable(id, attr));
    match variable {
      Some(ty) => ty.clone(),
      // A submodule is an attribute of its package once imported; we do not track whether it
      // has been, and anything else may be set in ways we do not model.
      None => self.module_value(&format!("{module}.{attr}")),
    }
  }

  /// `import a.b` binds `a`; `import a.b as c` binds `c` to `a.b`.
  pub(super) fn infer_import(&mut self, aliases: &'m [ImportAlias]) {
    for alias in aliases {
      self.load(&alias.name);
      match &alias.asname {
        Some(asname) => {
          let value = self.module_value(&alias.name);
          self.bind(asname, value);
        }
        None => {
          let top = alias.name.split('.').next().unwrap_or(&alias.name);
          let value = self.module_value(top);
          self.bind(top, value);
        }
      }
    }
  }

  /// `from module import name`: each name is a variable of the module, or a submodule.
  pub(super) fn infer_import_from(
    &mut self,
    level: u32,
    module: Option<&str>,
    names: &'m [ImportAlias],
  ) {
    let source = self
      .index
      .resolve(self.current, level, module)
      .filter(|name| self.index.contains(name));
    let Some(source) = source else {
      // Not part of the project.
      for alias in names.iter().filter(|alias| alias.name != "*") {
        self.bind(alias.asname.as_ref().unwrap_or(&alias.name), Ty::Unknown);
      }
      return;
    };
    self.load(&source);

    for alias in names {
      if alias.name == "*" {
        // Every public name the module has defined so far.
        let public: Vec<(String, Ty)> = self
          .index
          .module(&source)
          .map(|id| self.scope.module_variables(id))
          .unwrap_or_default()
          .into_iter()
          .filter(|(name, _)| !name.starts_with('_'))
          .collect();
        for (name, ty) in public {
          self.bind(&name, ty);
        }
        continue;
      }
      // A submodule is only loaded by importing it.
      let submodule = format!("{source}.{}", alias.name);
      if self.index.contains(&submodule) {
        self.load(&submodule);
      }
      let value = self.module_attribute(&source, &alias.name);
      self.bind(alias.asname.as_ref().unwrap_or(&alias.name), value);
    }
  }
}
