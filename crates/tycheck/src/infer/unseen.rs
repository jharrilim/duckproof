//! Code the checker does not follow: the standard library, a call over the limits, code run by
//! `exec`, a function handed to something that may call it later. One contract decides what
//! such code may do, and every place that meets it goes through here.
//!
//! Code not followed may do anything to what it can reach, and nothing else. It can reach:
//!
//! - what it is handed ([`TyCheck::escape`]): every object reachable from it may now hold
//!   anything and is forgotten (and any object that may be one of them); every function in it
//!   may be called, now or later ([`TyCheck::release_function`]); the methods of every
//!   instance in it may run; a class handed to it may be changed, so what its methods are is no
//!   longer certain;
//! - a module's namespace, when it is given one ([`TyCheck::hand_namespace`]): everything the
//!   module holds is handed to it, and any of its names may be rebound;
//! - for a function of the project it runs ([`TyCheck::run_unseen`], now) or may run
//!   ([`TyCheck::release_function`], at any time from now): what that function's body reaches,
//!   by the names it reads in its own module or the functions around it, and what its body was
//!   found to change ([`TyCheck::apply_effects`]).
//!
//! A value stored where the checker no longer follows it ([`TyCheck::forget_held`]) is not
//! handed to code, but may be changed through there: the objects in it are forgotten, and the
//! functions in it may be called from there.

use crate::hash::HashSet;

use hir::{Expr, ExprId};

use super::TyCheck;
use crate::ty::{ObjectKind, ObjectRef, Ty};

impl TyCheck<'_> {
  /// What name `name`, read by the body of function `id`, holds: a module-level function reads
  /// it in its own module, whatever module is running now; a nested one, in the functions
  /// around it, as they are now.
  pub(super) fn reached_name(&self, id: usize, name: &str) -> Option<Ty> {
    let info = &self.functions[id];
    if info.home_is_module {
      self
        .scope
        .module_variable(info.home as usize, name)
        .cloned()
    } else {
      // The frame of the call it was made in, or of a function around it, which need not be
      // among the innermost ones: a closure may be handed on inside a call it is passed to.
      match self.scope.lookup_in_activation(info.home, name) {
        Some(found) => Some(found.clone()),
        None => self.scope.lookup(name).cloned(),
      }
    }
  }

  /// The attributes of classes of the project that function `id` assigns, by class and name:
  /// those its body was seen to write, and those it writes through a name it does not bind
  /// that holds a class now (a method of a class writing the class by its name, which was not
  /// bound yet where the method was defined).
  pub(super) fn class_writes_of(&self, id: usize) -> Vec<(usize, String)> {
    let mut writes = self.functions[id].class_writes.clone();
    for (name, attr) in &self.functions[id].name_writes {
      if let Some(Ty::Class { id: class, .. }) = self.reached_name(id, name).map(|held| self.load(&held))
        && !writes.iter().any(|(seen, written)| *seen == class && written == attr)
      {
        writes.push((class, attr.clone()));
      }
    }
    writes
  }

  /// Name `name`, which the body of function `id` binds (`global` or `nonlocal`), may hold
  /// anything now.
  pub(super) fn rebind_reached(&mut self, id: usize, name: &str) {
    let info = &self.functions[id];
    if info.home_is_module {
      let module = info.home as usize;
      // Already not known: left as it is, so that what has not changed is seen not to have.
      if self.scope.module_variable(module, name).is_some_and(|held| *held != Ty::External) {
        self.scope.set_module_variable(module, name, Ty::External);
      }
    } else if !self.scope.narrow_in_activation(info.home, name, Ty::External) {
      // Not in the frame of the call it was made in: where it was found instead (see
      // `reached_name`).
      let home = info.home;
      self.scope.narrow(name, Ty::External);
      // Nothing has bound the variable of the function running yet: the one it made may have now.
      if self.scope.current_frame().activation == home
        && !self.scope.is_bound_in_a_function(name)
        && let Some(func) = self.fn_stack.last().and_then(|ctx| ctx.func)
        && self.def(func).locals.binary_search_by(|local| local.as_str().cmp(name)).is_ok()
      {
        self.bind(name, Ty::External);
      }
    }
  }

  /// Name `name`, which the body of function `id` reads (or binds, with `rebound`), may change
  /// at any time from now: what it is bound to later is as good as handed to the function.
  fn mark_reached_volatile(&mut self, id: usize, name: &str, rebound: bool) {
    let info = &self.functions[id];
    if info.home_is_module {
      self
        .scope
        .mark_module_volatile(info.home as usize, name, rebound);
    } else {
      self.scope.mark_volatile(name, rebound);
    }
  }

  /// Code not followed is given the namespace of `module` (`exec(code, globals())`): it is handed
  /// everything the module holds, and may bind any of its names.
  pub(super) fn hand_namespace(&mut self, module: usize) {
    let held: Vec<Ty> = self.scope.module_variables(module).into_values().collect();
    for value in &held {
      self.escape(value);
    }
    crate::heap::giving_up_for(
      "the module's namespace handed to code that is not followed, which may bind any of its names",
      || {
        if module == self.current {
          self.scope.forget_module();
        } else {
          for name in self.scope.module_variables(module).into_keys() {
            self.scope.set_module_variable(module, &name, Ty::External);
          }
        }
      },
    );
  }

  /// Notes that code of the project may have given each object and class in `ty` attributes under
  /// names that are not known (see [`GivenUnseen::classes`]).
  pub(super) fn note_given_unseen_names(&mut self, ty: &Ty) {
    self.given_unseen.classes.extend(self.scope.heap.classes_all(std::slice::from_ref(ty)));
    let members = match ty {
      Ty::Union(members) => &members[..],
      one => std::slice::from_ref(one),
    };
    for member in members {
      match member.undeclared().0 {
        Ty::Module(module) => {
          self.given_unseen.stubs.insert(module.to_string());
        }
        Ty::Stub(stub) | Ty::StubInstance(stub, _) => {
          self.given_unseen.stubs.insert(stub.name.to_string());
        }
        _ => {}
      }
    }
    for object in self.scope.heap.reachable(ty) {
      if let ObjectKind::Instance(class) = object.kind {
        self.given_unseen.classes.insert(class);
      }
    }
  }

  /// Handed a function of the project that sets attributes on what it is given, under names not
  /// known, code that is not followed may call it with any object it is handed too
  /// (`Thread(target=fill, args=(obj,))`).
  pub(super) fn note_handed_with_filler(&mut self, values: &[Ty]) {
    let fills = |id: &usize| {
      let info = &self.functions[*id];
      info.class.is_none() && info.def.fills_a_param
    };
    if self.scope.heap.functions_all(values).iter().any(fills) {
      for value in values {
        self.note_given_unseen_names(value);
      }
    }
  }

  /// Gives up on what is known about a value that code we do not evaluate got hold of. It may
  /// change any object in the value, so each is forgotten wherever the program state holds it,
  /// and it may call any function in the value, now or later.
  pub(super) fn escape(&mut self, ty: &Ty) {
    crate::heap::giving_up_unless_said("handed to code that is not followed", || {
      self.escape_for_reason_given(ty)
    });
  }

  /// [`TyCheck::escape`], for the reason already given.
  pub(super) fn escape_for_reason_given(&mut self, ty: &Ty) {
    self.escape_all(std::slice::from_ref(ty));
  }

  /// [`TyCheck::escape`] of each of `values`, for the reason already given: done for all of
  /// them at once, so that the store is searched once for what may be one of the objects they
  /// reach, not once for each. What each reaches does not depend on whether the others were
  /// given up on first.
  pub(super) fn escape_all(&mut self, values: &[Ty]) {
    // A module's namespace among them: everything the module holds, and its names.
    self.namespaces_handed_on_all(values);
    for id in self.scope.heap.functions_all(values) {
      self.release_function(id);
    }

    self.note_handed_with_filler(values);

    let escaped = self.scope.heap.reachable_all(values);

    // Whoever holds an instance, or a class, can call its methods.
    let mut classes: Vec<usize> = escaped
      .iter()
      .filter_map(|object| match object.kind {
        ObjectKind::Instance(class) => Some(class),
        _ => None,
      })
      .collect();
    // A value that may be one of several classes is each of them; one in a collection,
    // or that `functools.partial` holds, is handed on with it.
    for id in self.scope.heap.classes_all(values) {
      classes.push(id);
      self.undo_mark_class(id);
      // It may also give the class attributes we will not see, or change the ones it has.
      self.classes[id].opaque = true;
      self.classes[id].handed_on = true;
      self.note_class_given_up(id);
      self.patch_class(id);
    }
    // And the methods of its metaclass, which are the class's own attributes.
    let metaclasses: Vec<usize> = classes
      .iter()
      .filter_map(|class| self.classes[*class].metaclass)
      .collect();
    classes.extend(metaclasses);
    // Often many objects of a few classes.
    let mut seen = crate::hash::HashSet::default();
    for class in classes.into_iter().filter(|class| seen.insert(*class)) {
      for id in self.methods_of(class) {
        self.release_function(id);
      }
    }

    // An object that only may be one of the escaped ones is forgotten too (see
    // `Heap::may_be_one`). Code that gets hold of an object can change only what it can reach
    // from it.
    let mut kinds: Vec<(ObjectKind, Vec<ObjectRef>)> = Vec::new();
    for object in &escaped {
      // No other value may be one held by one value alone (a function's `__dict__`).
      if self.scope.heap.is_private(*object) {
        continue;
      }
      match kinds.iter_mut().find(|(kind, _)| *kind == object.kind) {
        Some((_, objects)) => objects.push(*object),
        None => kinds.push((object.kind, vec![*object])),
      }
    }
    // Which may be one of them is asked before they are lost.
    let forgotten: Vec<ObjectRef> = kinds
      .iter()
      .flat_map(|(kind, objects)| self.scope.heap.to_forget_with(*kind, objects))
      .collect();
    for object in &escaped {
      self.scope.heap.lose(*object);
    }
    for object in forgotten {
      self.scope.heap.forget(object);
    }
  }

  /// Forgets what the objects in `ty` hold, wherever the program state holds them. For objects
  /// that are still held somewhere, but under a type that no longer says so: a change made
  /// through there would not be seen, so nothing is claimed about them. Unlike
  /// [`TyCheck::escape`] this is not about code that may run.
  pub(super) fn forget_held(&mut self, ty: &Ty) {
    crate::heap::giving_up_unless_said(
      "kept where it is not followed (put somewhere not followed, or held under a type that no \
       longer says so)",
      || self.forget_held_now(ty),
    );
  }

  /// [`TyCheck::forget_held`], for the reason already given.
  fn forget_held_now(&mut self, ty: &Ty) {
    // A module's namespace held there can be used from there.
    self.namespaces_handed_on(ty);
    // A function held there can be called from there, and so can the methods of an object.
    for id in self.scope.heap.functions(ty) {
      self.release_function(id);
    }
    // Or those of an object of a class held there, made there.
    for class in self.scope.heap.classes_all(std::slice::from_ref(ty)) {
      for method in self.methods_of(class) {
        self.release_function(method);
      }
    }
    for object in self.scope.heap.reachable(ty) {
      if let ObjectKind::Instance(class) = object.kind {
        // Its class's methods, and its metaclass's, which `type(obj)` has.
        let metaclass = self.classes[class].metaclass;
        let mut methods = self.methods_of(class);
        if let Some(metaclass) = metaclass {
          methods.extend(self.methods_of(metaclass));
        }
        for method in methods {
          self.release_function(method);
        }
      }
      self.scope.heap.lose(object);
    }
  }

  /// Function `id` is now held by code we do not evaluate (a decorator, a registry, a generator
  /// that has not run yet), which may call it at any time. Every name its body can reach is
  /// volatile from here on: whatever the name holds, now or later, the function may change.
  ///
  /// *When* it may run is what the code holding it decides. That is any time from now, unless a
  /// library module says otherwise ([`TyCheck::runs_after_import`]): a test method is run by
  /// unittest only once every module has been imported, so it is released then
  /// ([`TyCheck::release_after_import`]), and what the modules do is followed without it.
  ///
  /// Releasing a function releases the functions it reaches, which can be a long chain, so they
  /// are queued rather than released recursively.
  pub(super) fn release_function(&mut self, id: usize) {
    // Code not followed may call it through its cache, which then holds what is not known.
    if self.functions[id].cached
      && !self.functions[id].cached_results.iter().any(|(key, result)| key.is_none() && *result == Ty::External)
    {
      self.functions[id].cached_results.push((None, Ty::External));
    }
    self.release_queue.push(id);
    if self.releasing {
      return;
    }
    self.releasing = true;
    while let Some(id) = self.release_queue.pop() {
      if self.released_outside_check(id) {
        continue;
      }
      if !self.modules_done && self.runs_after_import(id) {
        if !self.functions[id].released && !self.released_after_import.contains(&id) {
          self.undo_mark_added(Some(id), None);
          self.released_after_import.push(id);
        }
        continue;
      }
      self.undo_mark_function(id);
      if std::mem::replace(&mut self.functions[id].released, true) {
        continue;
      }
      if self.following.restoring > 0 || self.following.trying > 0 {
        self.released_in_call.push(id);
      }
      self.note_assigned_by_body(id);
      self.writes_through_sys_modules_unseen(id);
      // Modules its body imports that have not run yet may first run there, unseen.
      for module in self.imports.in_body.get(&id).cloned().unwrap_or_default() {
        if self.states[module] == super::ModuleState::NotStarted
          && self.imports.unrun.insert(module)
        {
          self.undo_mark_added(None, Some(module));
        }
        // Or one that ran in an earlier program: what it did there may be done there.
        self.may_import_unseen(&[module], true);
      }
      // And one it imports by a name not known may be any of them.
      if let Some(reach) = self.imports.by_name_in_body.get(&id).cloned() {
        self.imported_by_name_as_run(&reach);
      }
      let def = self.def(id);
      for name in &def.rebinds {
        self.mark_reached_volatile(id, name, true);
        self.rebind_reached(id, name);
      }
      for name in &def.free_names {
        self.mark_reached_volatile(id, name, false);
        match self.reached_name(id, name) {
          // It may make one and use it, which is not the class itself being changed: its
          // methods may run.
          Some(Ty::Class { id, .. }) => {
            let methods = self.methods_of(id);
            self.release_queue.extend(methods);
          }
          // A function it reaches is queued in turn, through `escape`.
          Some(held) => self.escape(&held),
          None => {}
        }
      }
      for (class, attr) in self.class_writes_of(id) {
        if !self.classes[class].volatile.contains(&attr) {
          self.undo_mark_class(class);
          self.note_class_attr_given_up(class, &attr);
          self.remembering.world_epoch += 1;
          self.class_attr_unknown(class, &attr);
          self.classes[class].volatile.push(attr);
        }
      }
      self.apply_effects(id);
      self.forget_closure_state(id);
      // It may be called without the arguments its defaults are for: they are handed on too.
      let defaults: Vec<Ty> = self.functions[id]
        .defaults
        .iter()
        .flatten()
        .filter(|value| value.holds_objects())
        .cloned()
        .collect();
      for value in &defaults {
        self.escape(value);
      }
    }
    self.releasing = false;
  }

  /// Every module has run: the functions handed to code that runs them only then may run now.
  /// Nothing the checker follows runs after this; what they may change of the classes is what
  /// is left to say.
  pub(super) fn release_after_import(&mut self) {
    self.modules_done = true;
    for id in std::mem::take(&mut self.released_after_import) {
      self.functions[id].released = true;
      self.note_assigned_by_body(id);
      self.remembering.function_epoch += 1;
      for (class, attr) in self.class_writes_of(id) {
        if !self.classes[class].volatile.contains(&attr) {
          self.note_class_attr_given_up(class, &attr);
          self.remembering.world_epoch += 1;
          self.class_attr_unknown(class, &attr);
          self.classes[class].volatile.push(attr);
        }
      }
    }
  }

  /// Function `id` may run without being followed: if it sets something on a module it reads
  /// out of `sys.modules`, which module is not seen, and any may be given attributes through
  /// it. What it reaches through its names is released, or run unseen, in turn.
  fn writes_through_sys_modules_unseen(&mut self, id: usize) {
    if !self.scope.is_forgetting() && self.def(id).writes_through_sys_modules {
      self.given_unseen.all_through_sys_modules = true;
    }
  }

  /// Function `id` may be running right now, called by code we do not evaluate: whatever its
  /// body can reach, directly or through the functions it calls, may have changed.
  pub(super) fn run_unseen(&mut self, id: usize) {
    // Running without being followed, it may raise anything.
    self.may_raise_anything();
    // Named only where the run explains what it gives up on.
    let name = if crate::heap::explaining() {
      self.def(id).name.clone()
    } else {
      String::new()
    };
    crate::heap::giving_up_because(
      || format!("changed by `{name}`, which may run without being followed"),
      || self.run_unseen_now(vec![id]),
    );
  }

  /// [`TyCheck::run_unseen`] for every method of `class`, any of which may be running: what
  /// they reach between them is gone through once, not once for each.
  pub(super) fn run_methods_unseen(&mut self, class: usize) {
    self.may_raise_anything();
    let name = if crate::heap::explaining() {
      self.classes[class].name.clone()
    } else {
      String::new()
    };
    let methods = self.methods_of(class);
    crate::heap::giving_up_because(
      || format!("changed by a method of `{name}`, which may run without being followed"),
      || self.run_unseen_now(methods),
    );
  }

  /// [`TyCheck::run_unseen`], for the reason already given.
  fn run_unseen_now(&mut self, mut pending: Vec<usize>) {
    let mut seen = HashSet::default();
    while let Some(id) = pending.pop() {
      // One released may run at any time already, and so may all it reaches: what it does
      // was given up on then, and what its names are given since is too.
      if !seen.insert(id) || self.functions[id].released {
        continue;
      }
      let def = self.def(id);
      // Not where a definition is checked, which runs nothing (8.7): what the body would run
      // is said of the function, where it may run (see `TyCheck::release_function`).
      if !self.scope.is_forgetting() {
        self.note_assigned_by_body(id);
      }
      self.writes_through_sys_modules_unseen(id);
      for name in &def.rebinds {
        self.rebind_reached(id, name);
      }
      // A function already run is not queued again: it would be passed over when its turn
      // came.
      for name in &def.free_names {
        let ty = match self.reached_name(id, name) {
          Some(Ty::Function { id, .. }) => {
            if !seen.contains(&id) {
              pending.push(id);
            }
            continue;
          }
          // It may make one and use it: any of its methods may run.
          Some(Ty::Class { id, .. }) => {
            let methods = self.methods_in_order(id);
            pending.extend(methods.into_iter().filter(|method| !seen.contains(method)));
            continue;
          }
          Some(ty) => ty,
          None => continue,
        };
        self.escape(&ty);
      }
      self.apply_effects(id);
      self.forget_closure_state(id);
    }
  }

  /// Forgets what inferring the body of function `id` changed outside it. This is what the body
  /// does as far as it could be followed, including through the functions it calls.
  pub(super) fn apply_effects(&mut self, id: usize) {
    for (class, attr) in self.class_writes_of(id) {
      self.undo_mark_class(class);
      self.class_attr_unknown_here(class, &attr);
      self.note_class_attr_given_up(class, &attr);
    }
    for name in self.functions[id].effects.clone() {
      let Some(held) = self.reached_name(id, &name) else {
        continue;
      };
      self.escape(&held);
      // Not an object whose contents were just forgotten (or one of several, or a lost value
      // that may be one of them): the variable itself was rebound.
      if !held.undeclared().0.is_objects() {
        self.rebind_reached(id, &name);
      }
    }
  }

  /// Forgets the variables function `id` closes over, if it is a closure whose enclosing
  /// function has returned: it ran, or may, without being followed.
  pub(super) fn forget_closure_state(&mut self, id: usize) {
    let info = &self.functions[id];
    if !info.home_is_module {
      let home = info.home;
      let def = self.def(id);
      self
        .scope
        .forget_closed_by(home, &def.free_names, &def.rebinds);
    }
  }

  /// Code we do not evaluate calls whatever `name` holds.
  pub(super) fn call_unseen(&mut self, name: &str) {
    // `module.function`, as lowering writes a call through a name's attribute.
    let held = match name.split_once('.') {
      Some((module, attr)) => match self.scope.lookup(module) {
        Some(Ty::Module(module)) => Some(self.module_attribute(&module.clone(), attr)),
        // Anything else was read, and so forgotten, already.
        _ => None,
      },
      None => self.scope.lookup(name).cloned(),
    };
    match held {
      Some(Ty::Function { id, .. }) => self.run_unseen(id),
      Some(Ty::BoundMethod { receiver, function }) => {
        if let Ty::Function { id, .. } = *function {
          self.run_unseen(id);
        }
        self.escape(&receiver);
      }
      // Making an object runs its constructor, and the code that made it may go on to call
      // anything the object has.
      Some(Ty::Class { id, .. }) => {
        self.run_methods_unseen(id);
      }
      None => {}
      Some(ty) => self.escape(&ty),
    }
  }

  /// Code that is not followed uses the objects `ty` refers to (compares them, hashes them,
  /// formats them), which runs methods of their classes. Whatever those reach may have
  /// changed, the objects included.
  pub(super) fn used_unseen(&mut self, ty: &Ty) {
    crate::heap::giving_up_unless_said(
      "used by code that is not followed (compared, hashed or formatted), which runs its methods",
      || self.used_unseen_now(ty),
    );
  }

  /// [`TyCheck::used_unseen`], for the reason already given.
  fn used_unseen_now(&mut self, ty: &Ty) {
    for object in self.scope.heap.reachable(ty) {
      let ObjectKind::Instance(class) = object.kind else {
        continue;
      };
      self.run_methods_unseen(class);
      self.scope.heap.forget(object);
    }
  }

  /// [`TyCheck::used_unseen`] when the use is one that only the methods `hooks` answer
  /// (comparing, hashing, formatting): an object whose class defines none of them, and
  /// cannot have been given one unseen, is left alone.
  pub(super) fn used_through(&mut self, ty: &Ty, hooks: &[&str]) {
    let objects = self.scope.heap.reachable(ty);
    self.objects_used_through(objects, hooks);
  }

  /// [`TyCheck::used_through`] for hashing `ty`: what is hashed is the value itself, or each
  /// item of a tuple or set (through tuples inside it), not everything those hold. Their own
  /// `__hash__` hashes what it hashes, and is followed.
  pub(super) fn hashed_through(&mut self, ty: &Ty, hooks: &[&str]) {
    let mut objects = Vec::new();
    self.hashed_objects(ty, false, &mut objects);
    self.objects_used_through(objects, hooks);
  }

  /// [`TyCheck::used_through`] for comparing `ty` for equality (as `in` does): the value itself,
  /// or what a tuple, list or set holds, item by item, not everything those hold. Their own
  /// `__eq__` compares what it compares, and is followed.
  pub(super) fn compared_through(&mut self, ty: &Ty, hooks: &[&str]) {
    let mut objects = Vec::new();
    self.hashed_objects(ty, true, &mut objects);
    self.objects_used_through(objects, hooks);
  }

  /// The objects hashing (or, with `lists`, comparing) `ty` runs methods of; see
  /// [`TyCheck::hashed_through`]. The sets, lists and dicts gone through are among them, each
  /// once: one may hold itself (`items.append(items)`, `items += [items]`).
  fn hashed_objects(&self, ty: &Ty, lists: bool, out: &mut Vec<ObjectRef>) {
    match ty {
      Ty::Ref(object)
        if matches!(object.kind, ObjectKind::Set(_) | ObjectKind::List | ObjectKind::Dict)
          && out.contains(object) => {}
      Ty::Ref(object) => match object.kind {
        ObjectKind::Instance(_) => {
          if !out.contains(object) {
            out.push(*object);
          }
        }
        // Each item was hashed as it was put in. A list or dict cannot be hashed at all.
        ObjectKind::Set(_) => {
          out.push(*object);
          if let Ty::Set(_, element, _) = self.load(ty) {
            self.hashed_objects(&element, lists, out);
          }
        }
        // Compared item by item; a list cannot be hashed at all.
        ObjectKind::List if lists => {
          out.push(*object);
          if let Ty::List(element, _) = self.load(ty) {
            self.hashed_objects(&element, lists, out);
          }
        }
        // Compared key by key and value by value; nor can a dict be hashed.
        ObjectKind::Dict if lists => {
          out.push(*object);
          if let Ty::Dict { key, value, .. } = self.load(ty) {
            self.hashed_objects(&key, lists, out);
            self.hashed_objects(&value, lists, out);
          }
        }
        // An `object` hashes and compares by identity: nothing of the project's runs.
        ObjectKind::List | ObjectKind::Dict | ObjectKind::Plain | ObjectKind::FunctionDict => {}
      },
      Ty::Tuple(items) => {
        for item in items {
          self.hashed_objects(item, lists, out);
        }
      }
      Ty::Union(members) => {
        for member in members {
          self.hashed_objects(member, lists, out);
        }
      }
      _ => {}
    }
  }

  fn objects_used_through(&mut self, objects: Vec<ObjectRef>, hooks: &[&str]) {
    // Classes whose methods have been run unseen here: once is as good as many times.
    let mut ran: Vec<usize> = Vec::new();
    for object in objects {
      let ObjectKind::Instance(made_as) = object.kind else {
        continue;
      };
      let Some(class) = self.class_of(&Ty::Ref(object)) else {
        // Nothing is known about it; the methods it was made with may still run.
        if !ran.contains(&made_as) {
          ran.push(made_as);
          self.run_methods_unseen(made_as);
        }
        continue;
      };
      let defined: Vec<usize> = hooks
        .iter()
        .filter_map(|hook| match self.class_attribute(class, hook) {
          Some(Ty::Function { id, .. }) => Some(*id),
          _ => None,
        })
        .collect();
      // The language looks these up on the class, never through `__getattr__`: a class with
      // one may define them only through bases not seen.
      let may_define = self.bases_hidden(class)
        || hooks
          .iter()
          .any(|hook| matches!(self.class_attribute(class, hook), Some(found) if !matches!(found, Ty::Function { .. })));
      if defined.is_empty() && !may_define {
        continue;
      }
      // Followed where it can be, with whatever else it is given not known. A hook that
      // changes nothing that was there before (peewee's `__hash__` returns what the object
      // holds; its `__eq__` makes an expression) leaves the object as it was, however often it
      // runs. Otherwise it runs unseen, and the object is forgotten.
      let mut unseen = may_define;
      let hooks = hooks.join("`, `");
      crate::heap::giving_up_because(
        || format!("used by code that is not followed, as `{hooks}` (which could not be followed)"),
        || {
          for method in defined {
            if !self.follow_hook(method, object) {
              self.run_unseen(method);
              unseen = true;
            }
          }
          if unseen {
            self.scope.heap.forget(object);
          }
        },
      );
    }
  }

  /// Syntax that is not modelled reads `names`. Nothing in it is a call, but if one of them
  /// holds an instance, its class may answer the syntax with a method (`x in box`, `box[1:2]`,
  /// `box % 2`), which can do anything to what it reaches.
  pub(super) fn escape_operands(&mut self, names: &[String]) {
    for name in names {
      let Some(ty) = self.scope.lookup(name) else {
        continue;
      };
      let objects = self.scope.heap.reachable(ty);
      if objects
        .iter()
        .any(|object| matches!(object.kind, ObjectKind::Instance(_)))
      {
        self.escape_name(name);
      }
    }
  }

  /// [`TyCheck::escape`] for the value of `expr`, which has type `ty`.
  pub(super) fn escape_expr(&mut self, expr: ExprId, ty: &Ty) {
    match &self.module.exprs[expr] {
      // Not yet what its name holds: the function a decorator is given.
      Expr::Name(name) if self.given(expr).is_none() => self.escape_name(name),
      _ => self.escape(ty),
    }
  }

  /// [`TyCheck::escape`] for the value of variable `name`.
  pub(super) fn escape_name(&mut self, name: &str) {
    if let Some(ty) = self.scope.lookup(name).cloned() {
      self.escape(&ty);
    }
  }
}
