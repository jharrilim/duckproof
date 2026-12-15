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
    let added: HashSet<&str> = modules
      .iter()
      .flat_map(|module| module.names.builtins_added.iter().map(String::as_str))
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
    for id in 0..modules.len() {
      let module = &modules[id];
      let mut found = Vec::new();
      // A star import from outside the project may bring in any name, and so may a file that
      // adds to the builtins without saying which.
      let unseen_builtins = modules
        .iter()
        .any(|module| module.names.builtins_added_unseen);
      if !unseen_builtins && let Some(starred) = self.star_names(id, &mut Vec::new()) {
        let package = self.index.is_package(id).then(|| self.index.name(id));
        // A module that reaches into `sys.modules` may be given names through it, by an
        // assignment to an attribute of what it finds there or by `setattr`; it rarely is.
        let reaches = module.names.reaches_sys_modules;
        for (name, range) in &module.names.unresolved {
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
            found.push(
              Diagnostic::new(
                Rule::MaybeMissingName,
                format!("`{source}` does not define `{name}`"),
                import.range,
              )
              .with_note(super::STDLIB_NOTE),
            );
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
          .with_note(super::VERSIONS_NOTE),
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
      && !self.assigned_not_on_self.contains(attr)
      && !self.index.contains(&format!("{module}.{attr}"))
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
    match self.scope.module_binds(id, attr)? {
      true => return Some(true),
      false => {}
    }
    let dunder = attr.starts_with("__") && attr.ends_with("__");
    let facts = &self.modules[id].names;
    if dunder
      || facts.dynamic
      || facts.sets_module_attributes
      || self.given_attributes_unseen(id)
      || self.assigned_not_on_self.contains(attr)
      || self.index.contains(&format!("{module}.{attr}"))
    {
      return None;
    }
    match self.scope.module_binds(id, "__getattr__") {
      Some(false) => Some(false),
      Some(true) => self
        .getattr_raises
        .borrow()
        .get(&(id, attr.to_string()))
        .map(|raises| !raises),
      None => None,
    }
  }

  /// Whether code run so far may have assigned `attr` on something other than `self` that is
  /// not known (`x.attr = ...`, `setattr(x, "attr", ...)`): on a class, perhaps.
  pub(super) fn may_have_assigned(&self, attr: &str) -> bool {
    self.assigned_so_far.contains(attr) || self.assigned_by_entry.contains(attr)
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
      &mut self.assigned_by_entry
    } else {
      &mut self.assigned_so_far
    };
    let mut grew = false;
    for name in names {
      grew |= into.insert(name.clone());
    }
    if grew {
      self.assigned_generation += 1;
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
      grew |= self.assigned_so_far.insert(name.clone());
    }
    if grew {
      self.assigned_generation += 1;
    }
    for module in self.imported_in_body.get(&id).cloned().unwrap_or_default() {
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
    if self.assigned_so_far.insert(attr.to_string()) {
      self.assigned_generation += 1;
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
      self.getattr_not_yet = Some(key);
      return;
    }
    let Some(Ty::Function { id, .. }) = bound else {
      return;
    };
    let before = self.scope.clone();
    let quiet = self.quiet;
    self.quiet += 1;
    let answer = self.call_value(id, vec![Ty::Str(Some(name.to_string()))]);
    // What it gives outlives the state it was worked out in.
    let answer = answer.map(|answer| self.scope.heap.detach(&answer));
    self.quiet = quiet;
    self.scope = before;
    let evaluated = answer.is_some();
    let raises = evaluated && !self.last_call_returned;
    self.getattr_raises.borrow_mut().insert(key.clone(), raises);
    match answer {
      Some(answer) if !raises => {
        self.getattr_answers.insert(key, answer);
      }
      _ => {
        self.getattr_answers.remove(&key);
      }
    }
  }

  /// Reports, as a warning, an attribute a method reads from `self` that no class the object
  /// may be of ever sets: not the class, the classes it inherits from, nor any subclass in the
  /// project, in their bodies or through `self` in their methods. Code outside the project
  /// may still set it (a subclass of its own, or an assignment on an object), so this is not
  /// proven.
  pub(super) fn check_unset_attributes(&mut self) {
    let modules = self.modules;
    let probed: HashSet<&str> = modules
      .iter()
      .flat_map(|module| module.names.probed_attributes.iter().map(String::as_str))
      .collect();
    // The methods of each class.
    let mut methods: Vec<Vec<usize>> = vec![Vec::new(); self.classes.len()];
    for (id, info) in self.functions.iter().enumerate() {
      if let Some(class) = info.class {
        methods[class].push(id);
      }
    }
    // What classes with a base not known at all set, in their bodies or through `self` in
    // their methods: any of them may be a subclass of any class here.
    let mut set_by_unknown: HashSet<String> = HashSet::default();
    for (class, info) in self.classes.iter().enumerate() {
      if !info.unknown_base {
        continue;
      }
      set_by_unknown.extend(info.attrs.keys().cloned());
      set_by_unknown.extend(info.declared.keys().cloned());
      for method in &methods[class] {
        set_by_unknown.extend(self.functions[*method].def.on_first.stores.iter().cloned());
      }
    }
    let mut seen = HashSet::default();
    let mut found = Vec::new();
    for class in 0..self.classes.len() {
      if methods[class].is_empty() {
        continue;
      }
      // Every class the object may be of, and every class each of those inherits from.
      let family: HashSet<usize> = (0..self.classes.len())
        .filter(|other| self.classes[*other].mro.contains(&class))
        .flat_map(|other| self.classes[other].mro.iter().copied())
        .collect();
      // A class meant to be completed by another: a mixin, or one an object of which, or of a
      // subclass, finds a method left for subclasses to write. Not a class that writes every
      // such method of the classes it inherits from (peewee's `Node.__sql__`): an object of
      // that class is complete as it is.
      let incomplete = family.iter().any(|member| {
        self.classes[*member].name.ends_with("Mixin")
          // A decorator on `__init__` may set anything (`@autoassign`).
          || methods[*member].iter().any(|method| {
            let def = self.functions[*method].def;
            def.name == "__init__" && def.is_decorated
          })
          || (self.classes[*member].mro.contains(&class) && self.lacks_a_method(*member, &methods))
      });
      if incomplete {
        continue;
      }
      let unsure = family.iter().any(|member| {
        let info = &self.classes[*member];
        // Not what code outside the project may do with the class, which is what this
        // warning is not sure of anyway.
        info.outside
          // What `dict` gives it is not listed among what the project sets.
          || info.holds_dict
          || info.changed_in_project
          || info.reads_hooked
          || info.writes_hooked
          || info.construction_unknown
          || info.decorated
          || info.slots_unknown
          || ["__getattr__", "__getattribute__", "__setattr__"]
            .iter()
            .any(|hook| info.attrs.contains_key(*hook))
          || methods[*member]
            .iter()
            .any(|method| self.functions[*method].def.on_first.dynamic)
      });
      if unsure {
        continue;
      }
      let mut set: HashSet<String> = set_by_unknown.clone();
      for member in &family {
        let info = &self.classes[*member];
        set.extend(info.attrs.keys().cloned());
        set.extend(info.declared.keys().cloned());
        set.extend(info.slots.iter().map(|slot| mangled(&info.name, slot)));
        // A function of the module bound in the class body is a method too.
        for value in info.attrs.values() {
          if let Ty::Function { id, .. } = value {
            set.extend(self.functions[*id].def.on_first.stores.iter().cloned());
          }
        }
        // Written in a method of this class, `self.__x` is `self._Class__x`.
        for method in &methods[*member] {
          set.extend(
            self.functions[*method]
              .def
              .on_first
              .stores
              .iter()
              .map(|attr| mangled(&info.name, attr)),
          );
        }
      }
      for method in &methods[class] {
        let info = &self.functions[*method];
        let def = info.def;
        if super::IMPLICIT_CLASS_METHODS.contains(&def.name.as_str())
          || !self.takes_the_object(*method)
        {
          continue;
        }
        for (written, range) in &def.on_first.reads {
          let attr = &mangled(&self.classes[class].name, written);
          if set.contains(attr)
            || probed.contains(attr.as_str())
            || self.assigned_not_on_self.contains(attr)
            || !seen.insert((info.module, *range))
          {
            continue;
          }
          let class_name = &self.classes[class].name;
          found.push((
            info.module,
            Diagnostic::new(
              Rule::UnsetAttribute,
              format!("`{class_name}` and its subclasses never set `{written}`"),
              *range,
            )
            .with_note(
              "reading it raises `AttributeError`, unless code outside the project sets it",
            ),
          ));
        }
      }
    }
    for (module, diagnostic) in found {
      self.diagnostics[module].push(diagnostic);
    }
  }

  /// Reports, as a warning, a private attribute set through `self` that nothing in the project
  /// reads, where one close to it is read: `self._coerce_x = False` beside reads of
  /// `self._coerce`. Likely a misspelling, which Python does not notice: the assignment makes
  /// a new attribute, and what reads the intended one sees an older value or none. Not proven:
  /// it may be kept only to hold a reference, or read by code outside the project.
  pub(super) fn check_unread_attributes(&mut self) {
    let modules = self.modules;
    let reads: HashSet<&str> = modules
      .iter()
      .flat_map(|module| module.names.private_reads.iter().map(String::as_str))
      .collect();
    // In each file, the unread names set in methods of classes whose readers are all known
    // to the project, and those set in any other.
    let mut unread: Vec<HashSet<&str>> = vec![HashSet::default(); modules.len()];
    let mut unsure: Vec<HashSet<&str>> = vec![HashSet::default(); modules.len()];
    for info in &self.functions {
      let def = info.def;
      for attr in &def.on_first.stores {
        if !hir::is_private(attr) || reads.contains(attr.as_str()) {
          continue;
        }
        // A class built on one from outside the project may have its attributes read there,
        // and one replaced or answering every attribute read itself, read in ways not seen.
        // Not one with `__getattr__`: it answers only for what is missing, which this is not.
        let known = info.class.is_some_and(|class| {
          !self.classes[class].mro.iter().any(|base| {
            let base = &self.classes[*base];
            base.outside || base.replaced || base.reads_hooked
          })
        });
        if known {
          unread[info.module].insert(attr.as_str());
        } else {
          unsure[info.module].insert(attr.as_str());
        }
      }
    }
    let mut found = Vec::new();
    for (id, module) in modules.iter().enumerate() {
      for (attr, range) in &module.names.private_self_stores {
        let attr = attr.as_str();
        if !unread[id].contains(attr) || unsure[id].contains(attr) {
          continue;
        }
        let Some(close) = closest(attr, &reads) else {
          continue;
        };
        found.push((
          id,
          Diagnostic::new(
            Rule::UnreadAttribute,
            format!("nothing in the project reads `{attr}`, but `{close}` is read"),
            *range,
          )
          .with_note(
            "likely a misspelling: what reads the other does not see this value, unless code outside the project reads this one",
          ),
        ));
      }
    }
    for (module, diagnostic) in found {
      self.diagnostics[module].push(diagnostic);
    }
  }

  /// Whether method `id` raises `NotImplementedError` in its body, outside any block: it is
  /// left for a subclass to write, or the class does not support it.
  fn left_to_write(&self, id: usize) -> bool {
    let info = &self.functions[id];
    info.def.body.iter().any(|stmt| {
      matches!(stmt, hir::Stmt::Raise { value: Some(raised) }
        if self.raises_not_implemented(info.module, *raised))
    })
  }

  /// Whether an object of `class` finds, through its MRO, a method left for a subclass to
  /// write. One that replaces a method a class further along writes does not count: that
  /// says the class does not support it (peewee's `Insert.where`), not that it is to be
  /// written.
  fn lacks_a_method(&self, class: usize, methods: &[Vec<usize>]) -> bool {
    let mro = &self.classes[class].mro;
    let defines = |member: usize, name: &str| {
      self.classes[member].attrs.contains_key(name)
        || methods[member]
          .iter()
          .any(|method| self.functions[*method].def.name == name)
    };
    let writes = |member: usize, name: &str| {
      defines(member, name)
        && !methods[member]
          .iter()
          .any(|method| self.functions[*method].def.name == name && self.left_to_write(*method))
    };
    mro.iter().enumerate().any(|(at, member)| {
      methods[*member].iter().any(|method| {
        let name = self.functions[*method].def.name.as_str();
        self.left_to_write(*method)
          && mro.iter().position(|other| defines(*other, name)) == Some(at)
          && !mro[at + 1..].iter().any(|other| writes(*other, name))
      })
    })
  }

  /// Whether `raised`, in module `module`, is `NotImplementedError` or a call of it.
  fn raises_not_implemented(&self, module: usize, raised: hir::ExprId) -> bool {
    let exprs = &self.modules[module].exprs;
    let named = |expr: hir::ExprId| matches!(&exprs[expr], hir::Expr::Name(name) if name == "NotImplementedError");
    match &exprs[raised] {
      hir::Expr::Call { callee, .. } => named(*callee),
      _ => named(raised),
    }
  }

  /// Whether method `id` is called with the object as its first argument: it is not
  /// decorated, or only as a property is.
  fn takes_the_object(&self, id: usize) -> bool {
    let info = &self.functions[id];
    let module = &self.modules[info.module];
    info.def.decorators.iter().all(|call| {
      let hir::Expr::Call { callee, .. } = &module.exprs[*call] else {
        return false;
      };
      match &module.exprs[*callee] {
        hir::Expr::Name(name) => matches!(name.as_str(), "property" | "cached_property"),
        hir::Expr::Attribute { attr, .. } => {
          matches!(
            attr.as_str(),
            "setter" | "getter" | "deleter" | "cached_property"
          )
        }
        _ => false,
      }
    })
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
    if self.modules_given_unseen.contains(&target)
      || (sys_modules
        && (self.given_through_sys_modules_all || self.given_through_sys_modules.contains(&target)))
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
          Some(Ty::Module(module)) => self.index.module(&module) == Some(target),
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
        && self.getattr_raises.borrow().get(&(target, name.to_string())) != Some(&true)
        && self.getattr_not_yet != Some((target, name.to_string())))
      || has(name)
      || (name.starts_with("__") && name.ends_with("__"))
      || self
        .star_names(target, &mut Vec::new())
        .is_none_or(|starred| starred.contains(name))
  }
}

/// The private name in `names` closest to `attr`, if one is within two edits of it, at most
/// two characters longer or shorter, and not too short to say much (`_z` is near any `_xyz`).
fn closest<'a>(attr: &str, names: &HashSet<&'a str>) -> Option<&'a str> {
  names
    .iter()
    .filter(|name| hir::is_private(name) && name.len() >= 4 && name.len().abs_diff(attr.len()) <= 2)
    .filter_map(|name| {
      let distance = edit_distance(attr, name);
      (distance <= 2).then_some((distance, *name))
    })
    .min()
    .map(|(_, name)| name)
}

/// How many characters must be inserted, deleted or replaced to turn `a` into `b`.
fn edit_distance(a: &str, b: &str) -> usize {
  let b: Vec<char> = b.chars().collect();
  let mut previous: Vec<usize> = (0..=b.len()).collect();
  for (i, x) in a.chars().enumerate() {
    let mut current = vec![i + 1];
    for (j, y) in b.iter().enumerate() {
      let replace = previous[j] + usize::from(x != *y);
      current.push(replace.min(previous[j + 1] + 1).min(current[j] + 1));
    }
    previous = current;
  }
  previous[b.len()]
}

/// `attr` as Python stores it when it is written in a method of class `class`: `__x` is
/// `_Class__x`.
fn mangled(class: &str, attr: &str) -> String {
  let class = class.trim_start_matches('_');
  if attr.starts_with("__") && !attr.ends_with("__") && !class.is_empty() {
    format!("_{class}{attr}")
  } else {
    attr.to_string()
  }
}

impl TyCheck<'_> {
  /// What `object` holds under `attr`, if anything, when the only reason it may hold anything
  /// is that the project assigns the name on something other than `self` (pwiz's
  /// `column.primary_key = False`), each time a literal: those literals. `None` when the object
  /// may have it for another reason, or the name is given anything else somewhere.
  pub(super) fn given_elsewhere(&self, object: &Ty, attr: &str) -> Option<Ty> {
    let given = self.assigned_literals.get(attr)?;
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
