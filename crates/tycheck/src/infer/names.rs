//! Names nothing binds, and names imported from a project module that does not define them.
//!
//! Which names a file binds and reads is worked out from its syntax when it is lowered (see
//! `hir::NameFacts`). What is left for here is what needs the other files: names a star import
//! brings in, submodules of a package, names other files add to the builtins, and what a
//! project module defines for another to import.

use crate::hash::HashSet;

use diagnostics::{Diagnostic, Rule};

use super::TyCheck;
use crate::ty::Ty;

/// Said of a name the project is ready for not to be there.
const ASKED_NOTE: &str = "the project is ready for this name not to be there (`except NameError`, or \
  `hasattr(builtins, ...)`), so something outside it may provide it";

/// Why a name nothing binds is only a warning in a module that reaches into `sys.modules`.
const SYS_MODULES_NOTE: &str = "the project reaches into `sys.modules`, through which a module \
  can be given names that are not written as bindings; it rarely is";

impl TyCheck<'_> {
  /// Reports, in every file, a read of a name that nothing binds, and an import of a name
  /// that the project module it is imported from does not define. Both raise when they run.
  pub(super) fn check_names(&mut self) {
    let modules = self.modules;
    // Names any file adds to the builtins, or may set on a module from outside it.
    let named_in_calls = builtins_named_in_calls(modules);
    let added: HashSet<&str> = modules
      .iter()
      .flat_map(|module| module.names.builtins_added.iter().map(String::as_str))
      .chain(named_in_calls.iter().flatten().copied())
      .collect();
    let assigned: HashSet<&str> = modules
      .iter()
      .flat_map(|module| module.assigned_attributes.iter().map(String::as_str))
      .collect();
    // Names any file is ready for not to be there: something outside may provide them, to every
    // file, as what is added to the builtins is.
    let asked: HashSet<&str> = modules
      .iter()
      .flat_map(|module| module.names.asked_names.iter().map(String::as_str))
      .collect();
    // An import hook may make up a submodule of any package.
    let import_hooks = modules
      .iter()
      .any(|module| module.names.reaches_import_hooks);
    let unseen_builtins =
      named_in_calls.is_none() || modules.iter().any(|module| module.names.builtins_added_unseen);
    for id in 0..modules.len() {
      let module = &modules[id];
      let mut found = Vec::new();
      // A star import from outside the project may bring in any name, and so may a file that
      // adds to the builtins without saying which.
      if !unseen_builtins && let Some(starred) = self.star_names(id, &mut Vec::new()) {
        let package = self.index.is_package(id).then(|| self.index.name(id));
        // A module that reaches into `sys.modules` may be given names through it, by an
        // assignment to an attribute of what it finds there or by `setattr`; it rarely is.
        let reaches = module.names.reaches_sys_modules;
        for hir::Unresolved { name, range, under } in &module.names.unresolved {
          // In a branch that no run of the code gets to.
          if under.iter().any(|(test, outcome)| self.names.never_came_out(id, *test, *outcome)) {
            continue;
          }
          let submodule =
            package.is_some_and(|package| self.index.contains(&format!("{package}.{name}")));
          if added.contains(name.as_str())
            || starred.contains(name)
            || submodule
            || (reaches && assigned.contains(name.as_str()))
          {
            continue;
          }
          let message = format!("`{name}` is not defined");
          found.push(if reaches {
            Diagnostic::new(Rule::MaybeUndefined, message, *range).with_note(SYS_MODULES_NOTE)
          } else if asked.contains(name.as_str()) {
            Diagnostic::new(Rule::MaybeUndefined, message, *range).with_note(ASKED_NOTE)
          } else {
            Diagnostic::new(Rule::Undefined, message, *range)
          });
        }
      }
      for import in &module.names.from_imports {
        if let Some(target) = self
          .index
          .resolve(id, import.level, import.module.as_deref())
          .and_then(|source| self.index.module(&source))
        {
          self.ask_module_getattr(target, &import.name);
        }
        let Some(source) = self
          .index
          .resolve(id, import.level, import.module.as_deref())
        else {
          continue;
        };
        let Some(target) = self.index.module(&source) else {
          // A module of the standard library whose stub has no such name.
          let name = &import.name;
          let py2_only = module
            .names
            .py2_only
            .iter()
            .any(|range| range.contains_range(import.range));
          if !self.index.contains(&source)
            && !py2_only
            && self.stdlib.lacks(&source, name)
            && !assigned.contains(name.as_str())
          {
            let message = format!("`{source}` does not define `{name}`");
            found.push(if self.stdlib.module_never_has(&source, name) {
              Diagnostic::new(Rule::MissingName, message, import.range)
            } else {
              Diagnostic::new(Rule::MaybeMissingName, message, import.range)
                .with_types_note(super::STDLIB_NOTE)
            });
          }
          continue;
        };
        let name = &import.name;
        let submodule =
          self.index.is_submodule(&source, name) || (import_hooks && self.index.is_package(target));
        if submodule
          || assigned.contains(name.as_str())
          || self.provides_through(target, name, false)
        {
          continue;
        }
        let message = format!("`{source}` does not define `{name}`");
        found.push(if self.provides(target, name) {
          // Only if something gives it the name through `sys.modules`.
          Diagnostic::new(Rule::MaybeMissingName, message, import.range)
            .with_note(SYS_MODULES_NOTE)
        } else {
          Diagnostic::new(Rule::MissingName, message, import.range)
        });
      }
      found.extend(self.missing_modules(module));
      for diagnostic in found {
        self.diagnostics[id].push(diagnostic);
      }
    }
  }

  /// The imports in `module` of modules of the standard library that the version of Python
  /// the code is to run on does not have. Not inside a `try` that catches a failed import,
  /// nor in a branch of an `if` that asks the version (or runs only on Python 2). Not for
  /// `distutils`, which setuptools provides once it is removed.
  fn missing_modules(&self, module: &hir::Module) -> Vec<Diagnostic> {
    let python = self.python;
    // Typeshed's stubs say nothing of Python 2.
    if python.0 < 3 {
      return Vec::new();
    }
    let show = |(major, minor): crate::stubs::PythonVersion| format!("{major}.{minor}");
    // Why the version does not have it, if it does not.
    let missing = |name: &str| -> Option<String> {
      let top = name.split('.').next().unwrap_or(name);
      if self.index.contains(name) || self.index.contains(top) || top == "distutils" {
        return None;
      }
      if !self.stdlib.has_module(name) {
        return None;
      }
      let (first, last) = crate::stubs::module_versions(name)?;
      if python < first {
        return Some(format!("it was added in {}", show(first)));
      }
      let last = last.filter(|last| python > *last)?;
      Some(format!("it was removed in {}", show((last.0, last.1 + 1))))
    };
    let guarded = |range: diagnostics::TextRange| {
      module
        .names
        .py2_only
        .iter()
        .chain(&module.names.version_tested)
        .any(|guard| guard.contains_range(range))
    };
    let mut found = Vec::new();
    for import in &module.names.imported_modules {
      if guarded(import.range) {
        continue;
      }
      // `from a import b`: `a.b` is looked at only when `a` is there.
      if import.maybe_attribute
        && let Some((package, _)) = import.name.rsplit_once('.')
        && missing(package).is_some()
      {
        continue;
      }
      if let Some(reason) = missing(&import.name) {
        found.push(
          Diagnostic::new(
            Rule::MissingModule,
            format!(
              "the standard library of Python {} has no module `{}`: {reason}",
              show(python),
              import.name
            ),
            import.range,
          )
          .with_types_note(super::VERSIONS_NOTE),
        );
      }
    }
    found
  }

  /// The names the star imports of module `id` bring in, following star imports of star
  /// imports. `None` if one of them brings in names that are not known: from outside the
  /// project, or from a module that binds names in ways not written as bindings.
  fn star_names(&self, id: usize, seen: &mut Vec<usize>) -> Option<HashSet<String>> {
    seen.push(id);
    let mut names = HashSet::default();
    for (level, module) in &self.modules[id].names.star_imports {
      let source = self.index.resolve(id, *level, module.as_deref())?;
      let target = self.index.module(&source)?;
      if seen.contains(&target) {
        continue;
      }
      let facts = &self.modules[target].names;
      if facts.dynamic || facts.reaches_sys_modules || facts.all_unknown {
        return None;
      }
      // What `__all__` lists, when it is written out, is what the import binds: each that the
      // module may have, as a name it binds, a submodule, or a name its `__getattr__`
      // answers. One it cannot have makes the star import itself fail. Without `__all__`,
      // every name the module binds (not those beginning with `_`, which may be bound all
      // the same by other means).
      let answers_any = facts.module_names.iter().any(|name| name == "__getattr__");
      match &facts.all_names {
        Some(listed) => names.extend(
          listed
            .iter()
            .filter(|name| {
              answers_any
                || facts.module_names.contains(*name)
                || self.index.contains(&format!("{source}.{name}"))
            })
            .cloned(),
        ),
        None => names.extend(facts.module_names.iter().cloned()),
      }
      names.extend(self.star_names(target, seen)?);
    }
    Some(names)
  }

  /// Whether reading `attr` from the project module `module` certainly fails: nothing binds
  /// it there, it is no submodule, and nothing may set it from outside.
  pub(super) fn module_lacks(&self, module: &str, attr: &str) -> bool {
    let Some(id) = self.index.module(module) else {
      return false;
    };
    let facts = &self.modules[id].names;
    let dunder = attr.starts_with("__") && attr.ends_with("__");
    !dunder
      // Bound where it is not written as a binding: through its namespace, or by `setattr`.
      && self.scope.module_variable(id, attr).is_none()
      && !facts.sets_module_attributes
      && !self.given_attributes_unseen(id)
      && !self.assigned.not_on_self.contains(attr)
      && !self.index.is_submodule(module, attr)
      && !self.provides(id, attr)
  }

  /// Whether module `module` of the project has `attr` now (3.3.2.1, 5.4.4): what it has bound
  /// so far, part way through running in a cycle too, or else what its `__getattr__` answers
  /// for the name, when it has been asked ([`TyCheck::ask_module_getattr`]). `None` where that
  /// is not known: a name bound on some paths only, a module that may be given names unseen,
  /// one assigned on things not known, or a submodule that may have been imported unseen.
  pub(super) fn module_has(&self, module: &str, attr: &str) -> Option<bool> {
    let id = self.index.module(module)?;
    if self.states[id] == super::ModuleState::NotStarted {
      return None;
    }
    if self.scope.module_binds(id, attr)? {
      return Some(true);
    }
    let dunder = attr.starts_with("__") && attr.ends_with("__");
    let facts = &self.modules[id].names;
    if dunder
      || facts.dynamic
      || facts.sets_module_attributes
      || self.given_attributes_unseen(id)
      || self.assigned.not_on_self.contains(attr)
      || self.index.is_submodule(module, attr)
    {
      return None;
    }
    match self.scope.module_binds(id, "__getattr__") {
      Some(false) => Some(false),
      Some(true) => self
        .module_getattr
        .raises
        .borrow()
        .get(&(id, attr.to_string()))
        .map(|raises| !raises),
      None => None,
    }
  }

  /// Whether code run so far may have assigned `attr` on something other than `self` that is
  /// not known (`x.attr = ...`, `setattr(x, "attr", ...)`): on a class, perhaps.
  pub(super) fn may_have_assigned(&self, attr: &str) -> bool {
    self.assigned.so_far.contains(attr) || self.assigned.by_entry.contains(attr)
  }

  /// Adds what module `id`'s code may assign on something other than `self`, for the
  /// statements `statements` of its body (all of them for `None`): they are running, or may.
  pub(super) fn note_assigned(&mut self, id: usize, statements: Option<usize>) {
    let module = &self.modules[id];
    let names: Vec<&String> = match statements {
      Some(index) => module
        .assigned_not_on_self_by_statement
        .get(index)
        .into_iter()
        .flatten()
        .collect(),
      None => module.assigned_attributes_not_on_self.iter().collect(),
    };
    let into = if self.entry == Some(id) {
      &mut self.assigned.by_entry
    } else {
      &mut self.assigned.so_far
    };
    let mut grew = false;
    for name in names {
      grew |= into.insert(name.clone());
    }
    if grew {
      self.assigned.generation += 1;
    }
  }

  /// Adds what the body of function `id`, and the functions nested in it, may assign on
  /// something other than `self`, and what the modules it imports that have not run may: it
  /// may run now, where it is not followed. A `def` does not run its body (8.7): what the body
  /// assigns is not assigned until then.
  pub(super) fn note_assigned_by_body(&mut self, id: usize) {
    let def = self.def(id);
    let mut grew = false;
    for name in &def.assigned_not_on_self {
      grew |= self.assigned.so_far.insert(name.clone());
    }
    if grew {
      self.assigned.generation += 1;
    }
    for module in self.imports.in_body.get(&id).cloned().unwrap_or_default() {
      if self.states[module] == super::ModuleState::NotStarted {
        self.note_assigned(module, None);
      }
    }
  }

  /// `attr` is assigned, or deleted, on `object` where the code doing it is followed: if
  /// what `object` is is not known, it may be a class.
  pub(super) fn note_assigned_on(&mut self, object: &Ty, attr: &str) {
    if self.scope.is_forgetting() || !Self::may_be_anything(&self.load(object)) {
      return;
    }
    if self.assigned.so_far.insert(attr.to_string()) {
      self.assigned.generation += 1;
    }
  }

  /// Whether `held` may be any object: nothing is known of what it is.
  fn may_be_anything(held: &Ty) -> bool {
    match held {
      Ty::External => true,
      Ty::Union(members) => members.iter().any(Self::may_be_anything),
      _ => false,
    }
  }

  /// Whether reading `attr` from the class `class` itself certainly fails: neither it nor a
  /// class it inherits from has the attribute, all of them are the project's and unchanged,
  /// and nothing may set the attribute from outside.
  pub(super) fn class_lacks(&self, class: usize, attr: &str) -> bool {
    self.class_lacks_as_defined(class, attr) && !self.may_have_assigned(attr)
  }

  /// [`TyCheck::class_lacks`], but for what may have been assigned under the name on
  /// something other than `self`: that the class, as its definition and what is known to have
  /// changed it say, has nothing under `attr`.
  pub(super) fn class_lacks_as_defined(&self, class: usize, attr: &str) -> bool {
    let dunder = attr.starts_with("__") && attr.ends_with("__");
    let info = &self.classes[class];
    let unsure = info.mro.iter().any(|base| {
      let base = &self.classes[*base];
      base.outside
        || base.replaced
        || base.handed_on
        || base.construction_unknown
        || base.attrs.contains_key("__slots__")
    });
    // `mro` is the one attribute every class has that is not a dunder.
    !dunder
      && attr != "mro"
      && !unsure
      && !self.is_opaque(class)
      && self.class_attribute(class, attr).is_none()
      && self.metaclass_attribute(class, attr).is_none()
  }

  /// Works out, if module `target` has a `__getattr__`, whether it raises on every path when
  /// asked for `name`, by following it with that name. Nothing it does is kept.
  pub(super) fn ask_module_getattr(&mut self, target: usize, name: &str) {
    // Asked afresh each time: what it answers may depend on what has been done since.
    let key = (target, name.to_string());
    let bound = self.scope.module_variable(target, "__getattr__").cloned();
    let running = self.states[target] == super::ModuleState::Running;
    if bound.is_none() && running && !self.scope.is_forgetting() {
      // Read while the module is still being imported, before its `__getattr__` is defined.
      self.module_getattr.not_yet = Some(key);
      return;
    }
    let Some(Ty::Function { id, .. }) = bound else {
      return;
    };
    let before = self.scope.clone();
    let answer = self.quietly(|this| this.call_value(id, vec![Ty::Str(Some(name.into()))]));
    // What it gives outlives the state it was worked out in.
    let answer = answer.map(|answer| self.scope.heap.detach(&answer));
    self.scope = before;
    let evaluated = answer.is_some();
    let raises = evaluated && !self.last_call.returned;
    self.module_getattr.raises.borrow_mut().insert(key.clone(), raises);
    match answer {
      Some(answer) if !raises => {
        self.module_getattr.answers.insert(key, answer);
      }
      _ => {
        self.module_getattr.answers.remove(&key);
      }
    }
  }

  /// Whether module `target` may be given attributes by a name nobody can list, from another
  /// file: through `sys.modules`, or by `setattr` on a name bound to it.
  fn given_attributes_unseen(&self, target: usize) -> bool {
    self.given_attributes_unseen_through(target, true)
  }

  /// [`TyCheck::given_attributes_unseen`], counting what a file that reaches into
  /// `sys.modules` may do through it only if `sys_modules`.
  pub(super) fn given_attributes_unseen_through(&self, target: usize, sys_modules: bool) -> bool {
    // Given names not known, so far: by `setattr` or through its namespace; or through
    // `sys.modules`, which is counted only if `sys_modules`.
    if self.given_unseen.modules.contains(&target)
      || (sys_modules
        && (self.given_unseen.all_through_sys_modules || self.given_unseen.through_sys_modules.contains(&target)))
    {
      return true;
    }
    // Not run yet on this path: what running it will give it is not known, and where the
    // program reaches into `sys.modules`, that may be names its code does not bind.
    if sys_modules
      && self.states[target] == super::ModuleState::NotStarted
      && self.modules.iter().any(|module| module.names.reaches_sys_modules)
    {
      return true;
    }
    // `setattr(name, ...)` under a name not written out, in code that may run without being
    // followed, on a name of its module bound to this one, or not bound yet. A local is not
    // counted: a module reaches one only where it was handed to code not followed, and a
    // module handed on keeps its names (see `TyCheck::modules_handed_on`); where the code is
    // followed, `setattr` on the module is seen (see `TyCheck::setattr_by_name`).
    self.modules.iter().enumerate().any(|(id, module)| {
      module.names.dynamic_setattr_targets.iter().any(|name| {
        match self.scope.module_variable(id, name) {
          Some(Ty::Module(module)) => self.index.module(module) == Some(target),
          Some(_) => false,
          None => module.names.module_names.iter().any(|bound| bound == name),
        }
      })
    })
  }

  /// Whether module `target` defines `name` for another to import, or may.
  fn provides(&self, target: usize, name: &str) -> bool {
    self.provides_through(target, name, true)
  }

  /// [`TyCheck::provides`], counting what a file that reaches into `sys.modules` may give the
  /// module through it only if `sys_modules`.
  fn provides_through(&self, target: usize, name: &str, sys_modules: bool) -> bool {
    let facts = &self.modules[target].names;
    let has = |name: &str| facts.module_names.iter().any(|bound| bound == name);
    facts.dynamic
      || (if sys_modules {
        facts.sets_module_attributes
      } else {
        facts.sets_attributes_by_name
      })
      || self.given_attributes_unseen_through(target, sys_modules)
      // Asked for any name it does not have, unless it raises for this one.
      || (has("__getattr__")
        && self.module_getattr.raises.borrow().get(&(target, name.to_string())) != Some(&true)
        && self.module_getattr.not_yet != Some((target, name.to_string())))
      || has(name)
      || (name.starts_with("__") && name.ends_with("__"))
      || self
        .star_names(target, &mut Vec::new())
        .is_none_or(|starred| starred.contains(name))
  }
}

impl TyCheck<'_> {
  /// What `object` holds under `attr`, if anything, when the only reason it may hold anything
  /// is that the project assigns the name on something other than `self` (pwiz's
  /// `column.primary_key = False`), each time a literal: those literals. `None` when the object
  /// may have it for another reason, or the name is given anything else somewhere.
  pub(super) fn given_elsewhere(&self, object: &Ty, attr: &str) -> Option<Ty> {
    let given = self.assigned.literals.get(attr)?;
    let lacks = match object {
      Ty::Class { id, .. } => self.class_lacks_as_defined(*id, attr),
      Ty::Ref(_) => match self.scope.heap.load(object) {
        Ty::Instance {
          class,
          attrs,
          partial: false,
          ..
        } => !attrs.contains_key(attr) && self.class_lacks_as_defined(class, attr),
        _ => false,
      },
      _ => false,
    };
    lacks.then(|| given.clone())
  }
}

/// The names the project's functions that add to the builtins what they are given (see
/// [`hir::BuiltinsAdder`]) are given, by all their calls. `None` where one is given a name not written out, or
/// is used other than by a call of it under its own name.
fn builtins_named_in_calls(modules: &[hir::Module]) -> Option<HashSet<&str>> {
  let mut named = HashSet::default();
  for adder in modules.iter().flat_map(|module| &module.names.builtins_adders) {
    let is_adder = |module: &hir::Module, expr: hir::ExprId| match &module.exprs[expr] {
      hir::Expr::Name(name) => *name == adder.function,
      hir::Expr::Attribute { attr, .. } => *attr == adder.function,
      _ => false,
    };
    for module in modules {
      if module.names.imported_renamed.contains(&adder.function) || module.names_in_strings.contains(&adder.function) {
        return None;
      }
      let mut called: HashSet<hir::ExprId> = HashSet::default();
      for (_, expr) in module.exprs.iter() {
        match expr {
          // What is unpacked says no names.
          hir::Expr::UnpackingCall { callee, .. } if is_adder(module, *callee) => return None,
          hir::Expr::Call { callee, args, keywords } if is_adder(module, *callee) => {
            called.insert(*callee);
            match &adder.named_by {
              hir::NamedBy::Keywords(own) => {
                named.extend(keywords.iter().map(|(name, _)| name.as_str()).filter(|name| !own.iter().any(|own| own == name)));
              }
              hir::NamedBy::Parameter(at, parameter) => {
                let given = keywords.iter().find(|(name, _)| name == parameter).map(|(_, value)| value);
                match given.or(args.get(*at)).map(|given| &module.exprs[*given]) {
                  Some(hir::Expr::Str(name)) => {
                    named.insert(name.as_str());
                  }
                  _ => return None,
                }
              }
            }
          }
          _ => {}
        }
      }
      if module.exprs.iter().any(|(id, _)| is_adder(module, id) && !called.contains(&id)) {
        return None;
      }
    }
  }
  Some(named)
}
