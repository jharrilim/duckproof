//! Reading an attribute where it is written, `object.attr` (6.3.1): what it gives, what is run to
//! give it (`__getattribute__`, a descriptor's `__get__`, `__getattr__`: 3.3.2), and what is said
//! where there is no such attribute.

use super::uses::Need;
use super::*;

impl<'m> TyCheck<'m> {
  /// The type of `object.attr`, where `object` (already inferred as `object_ty`) is the
  /// expression the attribute is read from. Reading from a parameter constrains it.
  pub(super) fn infer_attribute(&mut self, id: ExprId, object: ExprId, object_ty: &Ty, attr: &str) -> Ty {
    self.module_getattr.not_yet = None;
    // `cls.attr`, the class taken on trust: it may be one that inherits from it. A class method is
    // given that one.
    if let Some(held) = self.perhaps_inheriting(object_ty) {
      if !self.is_method_of_declared(held, attr) {
        return Ty::External;
      }
      return match self.infer_attribute(id, object, held, attr) {
        Ty::BoundMethod { receiver, function } if *receiver == *held => Ty::BoundMethod {
          receiver: Box::new(object_ty.clone()),
          function,
        },
        found => found,
      };
    }
    // A function's defaults read as a tuple not followed: they may be changed there.
    if matches!(attr, "__defaults__" | "__kwdefaults__" | "func_defaults") {
      self.defaults_read(object_ty);
    }
    // A method of a module's namespace, to be called later.
    if let Ty::Namespace(name) = object_ty {
      return self.namespace_attribute(name, attr);
    }
    // One of what it may be: as if read from that.
    if let Ty::Union(members) = object_ty
      && members.iter().any(|member| matches!(member, Ty::Namespace(_)))
    {
      for member in members {
        if let Ty::Namespace(name) = member {
          self.namespace_attribute(name, attr);
        }
      }
    }
    if let Ty::Module(module) = object_ty
      && let Some(target) = self.index.module(module)
    {
      self.ask_module_getattr(target, attr);
    }
    // Only read, an object's `__dict__` is what the object holds.
    if attr == "__dict__"
      && self.usage.reading_dict == Some(self.here(id))
      && let Some(namespace) = self.object_dict(object_ty)
    {
      return namespace;
    }
    // A class's `__dict__` cannot be written through: what the class itself holds.
    let only_read = self.usage.reading_dict == Some(self.here(id));
    if attr == "__dict__"
      && let Ty::Class { id, .. } = object_ty
      && let Some(namespace) = self.class_dict(*id, only_read)
    {
      return namespace;
    }
    // A class's name, as its class statement or `type(...)` gave it, unless something since
    // wrote one, or its metaclass answers for it.
    if attr == "__name__"
      && let Ty::Class { id, name } = object_ty
      && !self.classes[*id].replaced
      && !self.classes[*id].set_by_name
      && self.scope.class_attr(*id, "__name__").is_none()
      && self.classes[*id]
        .metaclass
        .is_none_or(|metaclass| self.class_attribute(metaclass, "__name__").is_none())
    {
      return Ty::Str(Some(name.clone()));
    }
    // Where a class was made, as Python put it in its namespace, unless something since wrote
    // one, or its metaclass answers for it.
    if attr == "__module__"
      && let Ty::Class { id, .. } = object_ty
      && !self.classes[*id].replaced
      && !self.classes[*id].set_by_name
      && !self.classes[*id].attrs.contains_key("__module__")
      && self.scope.class_attr(*id, "__module__").is_none()
      && self.classes[*id]
        .metaclass
        .is_none_or(|metaclass| self.class_attribute(metaclass, "__module__").is_none())
    {
      return self.classes[*id].dunder_module.clone();
    }
    // A class's `__mro__` and `__bases__`, as `type` made them, where they are known.
    if let Ty::Class { id, .. } = object_ty
      && let Some(classes) = match attr {
        "__mro__" => self.class_order(*id),
        "__bases__" => self.class_bases(*id),
        _ => None,
      }
    {
      return Ty::Tuple(classes);
    }
    // A module's `__dict__` is its namespace (5.4.4), as `vars(module)` is: what is written
    // through it, the module binds.
    if attr == "__dict__"
      && let Ty::Module(name) = object_ty
      && let Some(module) = self.index.module(name)
      && let Some(namespace) = self.namespace_of(module)
    {
      return namespace;
    }
    // A function's `__dict__` (`func_dict` on Python 2), the object itself, read through the
    // function or a method bound to it.
    if matches!(attr, "__dict__" | "func_dict")
      && let Some(dict) = Self::function_dict(object_ty)
    {
      return Ty::Ref(dict);
    }
    // The object's attributes can be changed through its `__dict__` without our seeing it.
    // So they can through its `__setattr__`, called later.
    if attr == "__dict__" || (attr == "__setattr__" && object_ty.instance_class().is_some()) {
      // Gone through or indexed, it is only read, whether or not what it holds is known.
      if self.usage.reading_dict != Some(self.here(id)) {
        self.note_given_unseen_names(object_ty);
      }
      self.escape_expr(object, object_ty);
      self.note_alias(object);
    }
    // A method of a list, set or dict read as a value (`add = items.append`): calling it later
    // changes the collection, unseen. Not a `defaultdict`'s `default_factory`, which is no
    // method.
    if attr != "__class__"
      && !(attr == "default_factory" && self.dict_class(object_ty).is_some())
      && matches!(
        self.load(object_ty),
        Ty::List(_, _) | Ty::Set(..) | Ty::Dict { .. }
      )
    {
      self.escape_expr(object, object_ty);
    }
    // A `__dunder__` read by name says nothing about the argument: every object has some of
    // them, `None` included, and the checker uses those names for what syntax requires.
    let constrained = match &self.module.exprs[object] {
      Expr::Name(name) if !is_dunder(attr) => self.scope.constrain_param(name, attr),
      _ => None,
    };
    let constrained = constrained.map(|(ty, required)| {
      if required {
        self.note_use(object, Need::Attr(id));
      }
      ty
    });
    // What the class has under this name may be a property, whose getter can hand out anything
    // the object holds. Not a value the class body only names (`version = sqlite_version`):
    // that was there already, not made for the class.
    if let Ty::Instance { class, attrs, .. } = self.load(object_ty)
      && attrs
        .get(attr)
        .is_none_or(|held| held.without_absent().is_some())
      && self.class_attribute(class, attr).is_some_and(Ty::says_nothing)
      && !self.plain_class_value(class, attr)
    {
      self.forget_held(object_ty);
    }
    if let Some(answered) = self.follow_read_hook(object_ty, attr, Some(self.module.span(id))) {
      return answered;
    }
    if let Some(answered) = self.read_from_each(object, object_ty, attr) {
      return answered;
    }
    self.run_read_hooks(object_ty, attr);
    // A module of the standard library its stub says has no such name. Not on a path only
    // Python 2 takes, whose standard library the stubs do not describe.
    let span = self.module.span(id);
    let py2_only = self
      .module
      .names
      .py2_only
      .iter()
      .any(|range| range.contains_range(span));
    if let Ty::Module(module) = object_ty
      && !py2_only
      && self.index.module(module).is_none()
      && !self.index.contains(module)
      && self.stdlib.lacks(module, attr)
      && !self.names.probed.contains(attr)
      && !self.assigned.not_on_self.contains(attr)
    {
      let message = format!("module `{module}` has no attribute `{attr}`");
      if self.stdlib.module_never_has(module, attr) && !self.given_unseen.stubs.contains(&**module) {
        self.error(Rule::MissingAttribute, message, span);
        return Ty::Error;
      }
      self.report(Diagnostic::new(Rule::MaybeMissingAttribute, message, span).with_types_note(STDLIB_NOTE));
      return Ty::External;
    }
    if let Some(answered) = self.report_stub_lacks(object_ty, attr, span) {
      return answered;
    }
    if *object_ty == Ty::External {
      self.note_late_read(object, Some(attr));
    }
    if let Some(answered) = self.report_tested_lacks(object, object_ty, attr, span) {
      return answered;
    }
    if !self.is_own_object(object) && self.report_declared_lacks(object_ty, attr, span) {
      return Ty::External;
    }
    let ty = match (constrained, self.property_getter(object_ty, attr)) {
      (Some(constrained), _) => constrained,
      (None, Some(getter)) => self.read_property(object_ty, attr, &getter),
      (None, None) if let Some(getter) = self.cached_getter(object_ty, attr) => {
        self.read_cached(object_ty, attr, &getter)
      }
      // `super(C, obj).attr`, a property of a class after `C`: its getter, run with `obj`.
      (None, None) if let Some((receiver, getter)) = self.super_property_getter(object_ty, attr) => {
        self.read_property(&receiver, attr, &getter)
      }
      (None, None) => self.attribute_ty(object_ty, attr, self.module.span(id)),
    };
    // What an object only declared to be of its class has is no word on what one made has. Nor
    // is what is no longer known of one: see `GivenUnseen::classes`.
    if self.following.depth > 0
      && ty != Ty::Error
      && self.is_own_object(object)
      && (!self.scope.heap.is_declared(object_ty) || self.scope.heap.kept_after_handed_on(object_ty))
      && !self.only_forgotten(object_ty, attr)
    {
      self.answered_on_self.insert((self.current, span.end()));
    }
    // `None` has no attribute but the ones every object has: had it been `None`, this path
    // would have ended here.
    if let Expr::Name(name) = &self.module.exprs[object]
      && !is_dunder(attr)
    {
      self.narrow_none(name, false);
    }
    self.forgotten_truth = if self.scope.is_forgetting() {
      self
        .class_value_truth(object_ty, attr)
        .map(|truth| (self.here(id), truth))
    } else {
      None
    };
    ty
  }

  /// Whether what `object` gets from its class under `attr` is truthy, when the object has
  /// nothing of its own under the name, the class and those it inherits from are the
  /// project's and have not been changed, and the value says. In a definition the value is
  /// forgotten; this is what it is now.
  pub(super) fn class_value_truth(&self, object: &Ty, attr: &str) -> Option<bool> {
    let Ty::Instance {
      class,
      attrs,
      partial: false,
      ..
    } = self.load(object)
    else {
      return None;
    };
    if attrs.contains_key(attr) || is_dunder(attr) || !self.reads_plainly(class) {
      return None;
    }
    let unchanged = self.classes[class].mro.iter().all(|id| {
      let info = &self.classes[*id];
      !info.outside && !info.replaced && !info.handed_on && info.patches == 0
    });
    if !unchanged {
      return None;
    }
    match self.class_attribute(class, attr)? {
      Ty::Function { .. } | Ty::Class { .. } | Ty::Descriptor(..) | Ty::Ref(_) => None,
      value => value.truthiness(),
    }
  }

  /// `class.attr` answered by `__get__` of a descriptor the class holds under the name (an
  /// object of a class of the project's that has one), handed `None` and the class, as Python
  /// reads an attribute of a class: peewee's `classmethod_only`, and the accessors it gives a
  /// model for its fields. Not where the metaclass has something under the name, which may
  /// come first, nor for one it reads attributes of classes through.
  pub(super) fn follow_class_read_hook(&mut self, class: usize, name: &str, attr: &str) -> Option<Ty> {
    if is_dunder(attr) || self.classes[class].outside {
      return None;
    }
    if let Some(metaclass) = self.classes[class].metaclass
      && (self.class_attribute(metaclass, attr).is_some()
        || self.class_attribute(metaclass, "__getattribute__").is_some())
    {
      return None;
    }
    let owner = Ty::Class {
      id: class,
      name: name.into(),
    };
    let held = self.held_on_each_path(class, attr);
    if !held.iter().any(|held| self.binds_by_get(held).is_some()) {
      return None;
    }
    Some(self.on_path_of_each(held, |this, held| {
      let Some((descriptor, kind)) = this.binds_by_get(held) else {
        return match held {
          // Not there: the read raises.
          Ty::Absent => Ty::Never,
          held => this.class_value(&owner, held),
        };
      };
      let Some(Ty::Function { id: get, .. }) = this.class_attribute(kind, "__get__").cloned() else {
        return this.builtin_method_get(&Ty::Ref(descriptor), kind, &owner).unwrap_or(Ty::External);
      };
      this.call_get(get, vec![Ty::Ref(descriptor), Ty::None, owner.clone()])
    }))
  }

  /// What class `class` holds under `attr`, its own or inherited: each thing it may be, on a
  /// path of its own, with [`Ty::Absent`] for a path on which there is nothing.
  pub(super) fn held_on_each_path(&self, class: usize, attr: &str) -> Vec<Ty> {
    match self.class_attribute(class, attr) {
      Some(Ty::Union(members)) => members.to_vec(),
      Some(Ty::External) => self
        .inherited_on_some_paths(class, attr)
        .unwrap_or_else(|| vec![Ty::External]),
      Some(held) => vec![held.clone()],
      None => vec![Ty::Absent],
    }
  }

  /// Each thing read under `attr` on `class`, where a class in its order sets it on some paths
  /// only and one after it has it too: what the first sets, and on the other paths what the
  /// next has (3.3.2, 4.2.1), [`Ty::Absent`] where none does. `None` where that is not why
  /// the attribute is not known (see [`TyCheck::class_attribute_through`]).
  pub(super) fn inherited_on_some_paths(&self, class: usize, attr: &str) -> Option<Vec<Ty>> {
    let info = &self.classes[class];
    let given_up = info.mro.iter().any(|base| {
      let base = &self.classes[*base];
      base.replaced || base.handed_on || base.set_by_name
    });
    if given_up || !self.given_unseen.by_name_seen.is_empty() || (info.outside && !info.plainly_outside) {
      return None;
    }
    let mut each = Vec::new();
    for (at, base) in info.trusted.iter().enumerate() {
      let Some((found, _)) = self.held_by_class(*base, attr) else {
        continue;
      };
      match found.without_absent() {
        Some(present) => each.push(present),
        None if at == 0 || each.is_empty() => return None,
        None => {
          each.push(found.clone());
          return Some(Self::each_of(each));
        }
      }
    }
    if each.len() < 2 {
      return None;
    }
    each.push(Ty::Absent);
    Some(Self::each_of(each))
  }

  pub(super) fn each_of(held: Vec<Ty>) -> Vec<Ty> {
    match Ty::union(held) {
      Ty::Union(members) => members.into_vec(),
      one => vec![one],
    }
  }

  /// What class `class` itself holds under `attr` on this path, not what it inherits, and
  /// whether that was written since its body ran.
  pub(super) fn held_by_class(&self, class: usize, attr: &str) -> Option<(&Ty, bool)> {
    // A function body writes it, and this body runs at a time not known: what it finds is
    // not known, or whether it finds anything.
    if self.scope.is_forgetting()
      && self.classes[class].written_in_bodies.iter().any(|name| name == attr)
    {
      return Some((&UNKNOWN.0, true));
    }
    let written = match self.classes[class].volatile.iter().any(|name| name == attr) {
      true => None,
      false => self.scope.class_attr(class, attr),
    };
    match written {
      // Taken out of the namespace the class was made from, on this path.
      Some(Ty::Never) => None,
      Some(written) => Some((written, true)),
      None => self.classes[class].attrs.get(attr).map(|found| (found, false)),
    }
  }

  /// Whether `held`, a value a class holds, is a descriptor of the project's that answers reads
  /// by a `__get__` that can be followed: its own, or that of the `classmethod` or
  /// `staticmethod` it is built on. The object, and its class.
  pub(super) fn binds_by_get(&self, held: &Ty) -> Option<(ObjectRef, usize)> {
    let Ty::Ref(
      descriptor @ ObjectRef {
        kind: ObjectKind::Instance(kind),
        ..
      },
    ) = held
    else {
      return None;
    };
    let answers = self.reads_plainly(*kind)
      && !self.scope.heap.is_declared(held)
      && (self.classes[*kind].wraps_function.is_some()
        || matches!(self.class_attribute(*kind, "__get__"), Some(Ty::Function { .. })));
    answers.then_some((*descriptor, *kind))
  }

  /// Whether an object of class `kind`, a descriptor, is a data descriptor (3.3.2.3): its class
  /// defines `__set__` or `__delete__`.
  pub(super) fn sets_too(&self, kind: usize) -> bool {
    ["__set__", "__delete__"]
      .iter()
      .any(|hook| self.class_attribute(kind, hook).is_some())
  }

  /// Whether reading `attr` from `object`, or from one of the objects it may be, may call the
  /// `__get__` of a descriptor of the project's that its class holds.
  pub(super) fn read_by_get(&self, object: &Ty, attr: &str) -> bool {
    match object {
      Ty::Union(members) => members.iter().any(|member| self.read_by_get(member, attr)),
      object => {
        let class = match object {
          Ty::Class { id, .. } => Some(*id),
          object => self.class_of(object),
        };
        class.is_some_and(|class| {
          let each = self.held_on_each_path(class, attr);
          let several = each.len() > 1;
          each
            .iter()
            .any(|held| self.binds_by_get(held).is_some() || several && is_property(held))
        })
      }
    }
  }

  /// Calls `get`, the `__get__` of a descriptor, with `args`. Where it is not followed it runs
  /// all the same, with what it is handed. Not where the budget has run out: nothing reached
  /// from there on is relied on (see [`TyCheck::with_budget`]).
  pub(super) fn call_get(&mut self, get: usize, args: Vec<Ty>) -> Ty {
    self.call_value(get, args.clone()).unwrap_or_else(|| {
      if self.budget.exhausted {
        return Ty::External;
      }
      self.run_unseen(get);
      for value in &args {
        self.escape(value);
      }
      Ty::External
    })
  }

  /// The read being done raises on this path, where others go on: the program as it is here is
  /// kept for what goes on from there, if anything does (see [`TyCheck::going_on_if_raised`]).
  pub(super) fn note_raising_path(&mut self) {
    // A handler around it may start from here (8.4), and so may a `finally`.
    self.raise_here();
    if let Some((depth, paths)) = &mut self.raising.paths
      && *depth == self.fn_stack.len()
    {
      paths.push(self.scope.clone());
    }
  }

  /// `read`, which reads an attribute for something that goes on where the read raises
  /// `AttributeError`, as `hasattr` and `getattr` with a default do: the program after it is as
  /// it is on the paths that raised as well as on the others.
  pub(super) fn going_on_if_raised<T>(&mut self, read: impl FnOnce(&mut Self) -> T) -> T {
    let none_yet = Some((self.fn_stack.len(), Vec::new()));
    let (given, raised) = self.with(|this| &mut this.raising.paths, none_yet, read);
    for path in raised.into_iter().flat_map(|(_, paths)| paths) {
      self.scope.merge_as(path, Cause::Ordinary(self.depth()));
      self.scope.leave_conditions(self.depth());
    }
    given
  }

  /// `read` done for each of `held`, only one of which there is on any path: each on a path of
  /// its own, and those that come back joined. What they give; `Never` if none comes back.
  pub(super) fn on_path_of_each(
    &mut self,
    mut held: Vec<Ty>,
    mut read: impl FnMut(&mut Self, &Ty) -> Ty,
  ) -> Ty {
    if held.len() == 1 {
      return read(self, &held.remove(0));
    }
    let before = self.scope.clone();
    let mut joined: Option<(Ty, Scope)> = None;
    let mut stopped = false;
    for held in &held {
      self.scope = before.clone();
      let given = read(self, held);
      // What ran raised, which ends the statement on this path and not on the others.
      let ended = self.raising.stopped.take().is_some();
      stopped |= ended;
      if given == Ty::Never || ended {
        self.note_raising_path();
        continue;
      }
      joined = Some(match joined.take() {
        None => (given, self.scope.clone()),
        Some((others, scope)) => {
          self.scope.merge_as(scope, Cause::Ordinary(self.depth()));
          self.scope.leave_conditions(self.depth());
          (Ty::union([others, given]), self.scope.clone())
        }
      });
    }
    let Some((given, scope)) = joined else {
      if stopped {
        self.stop_here();
      }
      return Ty::Never;
    };
    self.scope = scope;
    given
  }

  /// What reading `descriptor`, an object of class `kind` built on `classmethod` or
  /// `staticmethod` (see [`ClassInfo::wraps_function`]), through `owner` or an object of it
  /// gives, by the builtin's `__get__`: the function it holds bound to `owner`, or the function
  /// itself. `Unknown` where the function it holds is not known; `None` for any other object.
  pub(super) fn builtin_method_get(&self, descriptor: &Ty, kind: usize, owner: &Ty) -> Option<Ty> {
    let wraps = self.classes[kind].wraps_function?;
    let Ty::Instance { attrs, .. } = self.load(descriptor) else {
      return Some(Ty::External);
    };
    let Some(held) = attrs.get(HELD_FUNCTION).cloned() else {
      return Some(Ty::External);
    };
    Some(match wraps {
      DescriptorKind::Class => Ty::BoundMethod {
        receiver: Box::new(owner.clone()),
        function: Box::new(held),
      },
      _ => held,
    })
  }

  /// `object.attr` answered by a method of the project's that is followed: `__get__` of a
  /// descriptor the class holds under the name (an object of a class of the project's that
  /// has one), or `__getattr__` when neither the object nor its classes have the name. What
  /// the method returns, if it is followed; otherwise it runs unseen, as before.
  pub(super) fn follow_read_hook(
    &mut self,
    object_ty: &Ty,
    attr: &str,
    span: Option<TextRange>,
  ) -> Option<Ty> {
    if let Ty::Class { id, name } = object_ty {
      return self.follow_class_read_hook(*id, name, attr);
    }
    let class = self.class_of(object_ty)?;
    if is_dunder(attr) || !self.reads_plainly(class) {
      return None;
    }
    let name = self.class_name(class);
    let found = self.held_on_each_path(class, attr);
    // What the object holds under the name: there on every path, or on some only, where the
    // class answers on the others.
    let own = match self.load(object_ty) {
      Ty::Instance { attrs, partial, .. } => attrs
        .get(attr)
        .cloned()
        .or_else(|| (!partial).then_some(Ty::Absent)),
      _ => None,
    };
    let (own, held) = match own {
      Some(Ty::Absent) => (None, None),
      Some(held) => match held.without_absent() {
        Some(present) => (None, Some(present)),
        None => (Some(held), None),
      },
      // It may hold anything there, which comes after a data descriptor. After anything else
      // the class holds it comes first, and so may the read give anything: what the class
      // answers with runs unseen (see `run_read_hooks`).
      None if found
        .iter()
        .all(|found| self.binds_by_get(found).is_some_and(|(_, kind)| self.sets_too(kind))) =>
      {
        (None, None)
      }
      None => return None,
    };
    let several = found.len() > 1;
    if found
      .iter()
      .any(|found| self.binds_by_get(found).is_some() || several && is_property(found))
    {
      let owner = Ty::Class {
        id: class,
        name: name.into(),
      };
      return Some(self.on_path_of_each(found, |this, found| {
        this.read_through(object_ty, attr, found, &owner, own.as_ref(), held.as_ref())
      }));
    }
    let own = own.is_some();
    match self.class_attribute(class, attr).cloned() {
      // Not one `dict` has, on Python 3 or 2, for an object that is a dict: those are found
      // before `__getattr__` is asked.
      None if !own
        && !(self.classes[class].holds_dict
          && (self.dict_has(attr)
            || PY2_METHODS.contains(&("dict", attr)))) =>
      {
        let Some(Ty::Function { id: hook, .. }) =
          self.class_attribute(class, "__getattr__").cloned()
        else {
          return None;
        };
        let as_held = held.map(|held| (held, self.scope.clone()));
        let fuel = self.budget.fuel;
        let (answered, raised) = self.with(|this| &mut this.raising.raised, Some(Vec::new()), |this| {
          this.call_value(hook, vec![object_ty.clone(), Ty::Str(Some(attr.into()))])
        });
        // Looking a name up in a table nothing changes takes nothing from what the calls around it may
        // cost: it goes no further than the table.
        if !self.budget.exhausted
          && matches!(object_ty, Ty::Ref(table) if self.scope.heap.keeps_whole(table.id))
        {
          self.budget.fuel = fuel;
        }
        let raised = raised.unwrap_or_default();
        // It returns on no path, and each way out is `raise AttributeError`: the object has no
        // such attribute, as Python says by raising it.
        if let (Some(Ty::Never), Some(span)) = (&answered, span)
          && as_held.is_none()
          && !raised.is_empty()
          && raised.iter().all(|kind| *kind == Raised::AttributeError)
        {
          self.error(
            Rule::MissingAttribute,
            format!("`{name}` has no attribute `{attr}`"),
            span,
          );
          return Some(Ty::Error);
        }
        answered.map(|answered| self.or_held(as_held, answered))
      }
      _ => None,
    }
  }

  /// `object.attr`, on a path where the object's class, `owner`, holds `found` under the name
  /// ([`Ty::Absent`] for nothing), and the object itself holds `own`, or `held` on some paths
  /// only (3.3.2.3). A data descriptor answers first, then what the object holds, then what the
  /// class does: what `__get__` gives, for a descriptor. `Never` where the read raises.
  pub(super) fn read_through(
    &mut self,
    object: &Ty,
    attr: &str,
    found: &Ty,
    owner: &Ty,
    own: Option<&Ty>,
    held: Option<&Ty>,
  ) -> Ty {
    if let Ty::Descriptor(DescriptorKind::Property(..), getter) = found {
      return self.read_property(object, attr, getter);
    }
    let binds = self.binds_by_get(found);
    // What the object has itself comes first, unless the descriptor also sets.
    let sets = binds.is_some_and(|(_, kind)| self.sets_too(kind));
    if let Some(own) = own
      && !sets
    {
      return own.clone();
    }
    let as_held = held
      .filter(|_| !sets)
      .map(|held| (held.clone(), self.scope.clone()));
    let got = match binds {
      Some((descriptor, kind)) => match self.class_attribute(kind, "__get__").cloned() {
        Some(Ty::Function { id: get, .. }) => self.or_getattr(object, attr, |this| {
          this.call_get(get, vec![Ty::Ref(descriptor), object.clone(), owner.clone()])
        }),
        _ => self
          .builtin_method_get(&Ty::Ref(descriptor), kind, owner)
          .unwrap_or(Ty::External),
      },
      None if *found == Ty::Absent => self.or_getattr(object, attr, |_| Ty::Never),
      None => self.class_value(object, found),
    };
    self.or_held(as_held, got)
  }

  /// What a read gives where the object holds something of its own under the name on some paths
  /// only, and its class answered with `got` on the others (3.3.2): `as_held` is what the object
  /// holds there and the program as it was before the class was asked, which is what it still is
  /// on the paths where it was not. `got` alone where the object holds nothing.
  pub(super) fn or_held(&mut self, as_held: Option<(Ty, Scope)>, got: Ty) -> Ty {
    let Some((held, scope)) = as_held else {
      return got;
    };
    if got == Ty::Never {
      // The read raised where the class was asked: only the other paths go on.
      self.note_raising_path();
      self.scope = scope;
      return held;
    }
    self.scope.merge_as(scope, Cause::Ordinary(self.depth()));
    self.scope.leave_conditions(self.depth());
    Ty::union([held, got])
  }

  /// `object.attr`, where `object` may be one of several, and a descriptor of the project's
  /// answers for one of them: each is read on a path of its own. `None` for any other.
  pub(super) fn read_from_each(&mut self, object: ExprId, object_ty: &Ty, attr: &str) -> Option<Ty> {
    let Ty::Union(members) = object_ty else {
      return None;
    };
    let property = |member: &Ty| {
      self.class_of(member).is_some_and(|class| {
        self
          .held_on_each_path(class, attr)
          .iter()
          .any(is_property)
      })
    };
    if is_dunder(attr) || !(self.read_by_get(object_ty, attr) || members.iter().any(property)) {
      return None;
    }
    Some(self.on_path_of_each(members.to_vec(), |this, member| {
      let Some(Ty::Function { id: getter, .. }) = this.property_getter(member, attr) else {
        return this.read_named(object, member, attr);
      };
      // Followed as far as a short getter goes. A longer one may go down all that its object
      // holds, level by level (the resolvers of django's urls), for each object it may be:
      // it is run unseen, and what it gives is not known.
      let before = this.scope.clone();
      let (read, ran_out) =
        this.with_budget(GETTER_BUDGET, true, |this| this.read_named(object, member, attr));
      if !ran_out {
        return read;
      }
      this.scope = before;
      if !this.budget.exhausted {
        this.run_unseen(getter);
        this.escape(member);
      }
      Ty::External
    }))
  }

  /// Whether reading an attribute of an object of `class` goes as Python's rules say, as far
  /// as the checker can see: no `__getattribute__`, nothing outside the project it is built
  /// from, and no class of it changed in a way that was not followed.
  pub(super) fn reads_plainly(&self, class: usize) -> bool {
    let info = &self.classes[class];
    !info.outside
      && !info.reads_hooked
      && info.mro.iter().all(|base| {
        let base = &self.classes[*base];
        !base.replaced && !base.handed_on && !base.changed_in_project
      })
  }

  /// Runs, unseen, the methods of the class that reading `attr` from `object_ty` runs:
  /// `__getattribute__` always, `__getattr__` when the attribute is not found the usual way,
  /// and `__get__` of what the class holds under the name.
  pub(super) fn run_read_hooks(&mut self, object_ty: &Ty, attr: &str) {
    if let Ty::Union(members) = object_ty {
      for member in members {
        self.run_read_hooks(member, attr);
      }
      return;
    }
    if let Some(class) = self.class_of(object_ty) {
      let found = self.has_attribute(object_ty, attr) == Some(true);
      // Each descriptor the class may hold there. What the object certainly holds itself comes
      // first, unless the descriptor also sets: its `__get__` does not run.
      let descriptors: Vec<usize> = self
        .held_on_each_path(class, attr)
        .iter()
        .filter_map(Ty::instance_class)
        .filter(|held| !(self.holds_own(object_ty, attr) && self.certainly_not_data_descriptor(*held)))
        .collect();
      let mut hooks = Vec::new();
      for (owner, hook) in [
        (Some(class), "__getattribute__"),
        ((!found).then_some(class), "__getattr__"),
      ]
      .into_iter()
      .chain(descriptors.iter().map(|held| (Some(*held), "__get__")))
      {
        if let Some(owner) = owner
          && let Some(Ty::Function { id, .. }) = self.class_attribute(owner, hook)
        {
          hooks.push(*id);
        }
      }
      // It is given the object, and may change it.
      if !hooks.is_empty() {
        for object in self.scope.heap.reachable(object_ty) {
          self.scope.heap.forget(object);
        }
      }
      for hook in hooks {
        self.run_unseen(hook);
      }
    }
  }

  /// What class `class` holds under `attr` is not known on every path from here on, and it may
  /// hold something there where it held nothing: a new attribute hides whatever a base class
  /// has under the name. Writing `cls.attr` adds that one name to the class's namespace
  /// (3.3.2): the class may not have it, and has every other name, `__getattr__` among them,
  /// as it did.
  pub(super) fn class_attr_unknown(&mut self, class: usize, attr: &str) {
    let info = &mut self.classes[class];
    info.attrs_given_up += 1;
    match info.attrs.get_mut(attr) {
      Some(existing) => *existing = Ty::External,
      None => {
        info.attrs.insert(attr.to_string(), Ty::union([Ty::External, Ty::Absent]));
      }
    }
  }

  /// What class `class` holds under `attr` is not known on this path: a call that may have
  /// written it was not followed.
  pub(super) fn class_attr_unknown_here(&mut self, class: usize, attr: &str) {
    if attr == GIVEN_FROM {
      self.given_unseen.from_ever.insert(class, Ty::External);
    }
    let before = self.own_class_attribute(class, attr);
    self.scope.note_class_attr_before(class, attr, before);
    self.scope.set_class_attr(class, attr, Ty::External);
  }

  /// [`TyCheck::class_attr_unknown_here`], where what may have written it is a module's run
  /// that is known, done again by an import. The names it gives the class values under are
  /// then taken from where that run took them.
  pub(super) fn class_attr_written_again(&mut self, class: usize, attr: &str) {
    match self.given_unseen.from_ever.get(&class).cloned() {
      Some(from) if attr == GIVEN_FROM => {
        let before = self.own_class_attribute(class, attr);
        self.scope.note_class_attr_before(class, attr, before);
        self.scope.set_class_attr(class, attr, from);
      }
      _ => self.class_attr_unknown_here(class, attr),
    }
  }

  /// The attribute `attr` that `class` defines or inherits: the first one found along its
  /// method resolution order.
  pub(super) fn class_attribute(&self, class: usize, attr: &str) -> Option<&Ty> {
    // What is found in a body gone through as it is declared is not proven anyway.
    self.class_attribute_through(class, attr, self.declared.now)
  }

  /// What class `class` itself holds under `attr` on this path, not what it inherits: what was
  /// written on it, or else what its body gave it. What a path that writes it is joined with
  /// where another does not (see [`crate::scope::Scope::note_class_attr_before`]).
  pub(super) fn own_class_attribute(&self, class: usize, attr: &str) -> Option<Ty> {
    match self.scope.class_attr(class, attr) {
      Some(Ty::Never) => None,
      Some(written) => Some(written.clone()),
      None => self.classes[class].attrs.get(attr).cloned(),
    }
  }

  /// [`TyCheck::class_attribute`], taking what the classes define to be there still when
  /// code that is not followed has had hold of them, if `as_written`: it rarely replaces
  /// what they define.
  pub(super) fn class_attribute_through(
    &self,
    class: usize,
    attr: &str,
    as_written: bool,
  ) -> Option<&Ty> {
    let info = &self.classes[class];
    // Whatever is inferred from the answer depends on these classes staying as they are.
    self.consulted.borrow_mut().extend(&info.mro);
    if info.mro.iter().any(|base| {
      let base = &self.classes[*base];
      base.replaced || (base.handed_on && !as_written)
    }) {
      return Some(&*UNKNOWN);
    }
    // Which `Generic` has on Python 3.8 to 3.11.
    if attr == "_is_protocol" && info.mro.iter().any(|base| self.lists_generic(*base)) {
      return Some(&*UNKNOWN);
    }
    // Given attributes under names not known: whatever is found, or not, may be otherwise.
    let by_name = info.mro.iter().any(|base| self.classes[*base].set_by_name);
    if by_name {
      self.relied.on_unseen.set(Some(SET_BY_NAME_NOTE));
    }
    let own = |class: usize| self.held_by_class(class, attr);
    // Given values under names it did not have (see `GIVEN_BY_NAME`): where in the order
    // attributes are found in.
    let pooled: Vec<usize> = match self.given_unseen.by_name_seen.is_empty() {
      true => Vec::new(),
      false => info
      .trusted
      .iter()
      .enumerate()
      .filter(|(_, class)| self.given_by_name(**class).is_some())
      .map(|(at, _)| at)
      .collect(),
    };
    let Some((at, (found, written))) = info
      .trusted
      .iter()
      .enumerate()
      .find_map(|(at, class)| Some((at, own(*class)?)))
    else {
      // Not there as defined: one of those values, unless every class has the name, or its
      // metaclass does, so that it was not a name the class did not have.
      return match pooled.as_slice() {
        [] => None,
        _ if self.every_class_has(attr) || self.metaclass_attribute(class, attr).is_some() => None,
        [one] if self.given_may_be(info.trusted[*one], attr) => self.given_by_name(info.trusted[*one]),
        [_] => None,
        _ => Some(&*UNKNOWN),
      };
    };
    // Found below a class given values by name, written there since it was made: one of those
    // values may hide it.
    if written && pooled.iter().any(|pool| *pool < at) {
      return Some(&*UNKNOWN);
    }
    // Set on the class on some paths only: elsewhere what it inherits, as that is when read,
    // which is not kept with it.
    if found.without_absent().is_some()
      && info.trusted[at + 1..]
        .iter()
        .any(|class| own(*class).is_some())
    {
      return Some(&*UNKNOWN);
    }
    match found {
      Ty::Function { .. } | Ty::Class { .. } | Ty::Descriptor(..) => Some(found),
      // From outside, a class's metaclass may answer first. `type`'s own data descriptors are
      // known, and a metaclass of the project whose only base from outside is `type` has
      // nothing else in their place.
      _ if info.outside
        && !(info.metatype && !TYPE_DESCRIPTORS.contains(&attr))
        && !info.plainly_outside =>
      {
        Some(&*UNKNOWN)
      }
      // A value its body wrote is what was most likely put in its place by name (peewee's
      // fields, replaced by what reads them); one written by name since, not.
      _ if by_name && !written => Some(&*UNKNOWN),
      _ => Some(found),
    }
    .map(|found| match found {
      // Nor, though it is a method, one the metaclass's own code names: it may well be what
      // it puts in its place (`namespace["render"] = ...`).
      Ty::Function { .. } if by_name && !written && self.named_by_metaclass(class, attr) => {
        &UNKNOWN
      }
      found => found,
    })
  }

  /// What class `class` itself was given under names not known (see [`GIVEN_BY_NAME`]): on this
  /// path, or, once the module that made it has run, kept with the class.
  pub(super) fn given_by_name(&self, class: usize) -> Option<&Ty> {
    if !self.given_unseen.by_name_seen.contains(&class) {
      return None;
    }
    self
      .scope
      .class_attr(class, GIVEN_BY_NAME)
      .or_else(|| self.classes[class].attrs.get(GIVEN_BY_NAME))
  }

  /// Whether what class `class` was given under names not known may be under `attr`: those
  /// names were not all taken from classes of the standard library that do not define it (see
  /// [`GIVEN_FROM`]).
  pub(super) fn given_may_be(&self, class: usize, attr: &str) -> bool {
    let from = self
      .scope
      .class_attr(class, GIVEN_FROM)
      .or_else(|| self.classes[class].attrs.get(GIVEN_FROM));
    let Some(from) = from else {
      return true;
    };
    let members = match from {
      Ty::Union(members) => &members[..],
      one => std::slice::from_ref(one),
    };
    members.iter().any(|member| match member {
      Ty::Absent => false,
      Ty::Stub(stub) => match &*self.stdlib.get(stub.id) {
        crate::stubs::StubItem::Class { source, class, .. } => !matches!(
          self.stdlib.instance_member(source, class, attr),
          crate::stubs::InstanceMember::Missing
        ),
        _ => true,
      },
      _ => true,
    })
  }

  /// Whether `attr` is an attribute every class has, from `object` or `type`, as their stubs
  /// declare them: never a name a class does not have.
  pub(super) fn every_class_has(&self, attr: &str) -> bool {
    ["object", "type"].iter().any(|name| {
      let Some(class) = self.stdlib.class_named("builtins", name) else {
        return false;
      };
      let Ty::Stub(stub) = self.stdlib.value(class) else {
        return false;
      };
      let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
        return false;
      };
      !matches!(
        self.stdlib.instance_member(source, class, attr),
        crate::stubs::InstanceMember::Missing
      )
    })
  }

  /// Whether what objects of `class` get from it under `attr` is a value the body of the class
  /// that defines it only names (see [`ClassInfo::plain_values`]), and nothing has changed
  /// that class, or any `class` inherits from, since.
  pub(super) fn plain_class_value(&self, class: usize, attr: &str) -> bool {
    let info = &self.classes[class];
    let unchanged = !info.outside
      && info.mro.iter().all(|base| {
        let base = &self.classes[*base];
        !base.replaced && !base.handed_on && !base.changed_in_project && !base.set_by_name
      });
    let owner = info
      .trusted
      .iter()
      .find(|owner| self.classes[**owner].attrs.contains_key(attr));
    unchanged
      && owner.is_some_and(|owner| {
        let owner = &self.classes[*owner];
        owner.plain_values.iter().any(|name| name == attr)
          && !owner.impure_writes.iter().any(|name| name == attr)
      })
  }

  /// Whether `class` may have attributes that are not known: it or a class it inherits from
  /// has a base outside the project, or has been changed in a way that was not followed.
  pub(super) fn is_opaque(&self, class: usize) -> bool {
    let info = &self.classes[class];
    info.opaque
      || info
        .mro
        .iter()
        .any(|base| self.classes[*base].opaque || self.classes[*base].getattr_hooked)
  }

  /// What `attr` of `object`, an object of `class`, is where no class of the project it inherits
  /// from defines it, and one of the standard library's that a class statement lists does: that
  /// class's method, as its stub declares it, bound to the object. A name is looked for along
  /// the class's method resolution order (3.3.3.4), whose classes of the project come first here.
  /// `None` unless every base of each class is known, and none of them has been changed or
  /// answers attribute reads itself.
  pub(super) fn library_method(&self, object: &Ty, class: usize, attr: &str) -> Option<Ty> {
    let mut listed = Vec::new();
    for base in &self.classes[class].mro {
      let info = &self.classes[*base];
      if info.replaced || info.set_by_name || info.getattr_hooked || info.reads_hooked {
        return None;
      }
      listed.extend(info.library_bases.as_ref()?.iter().copied());
    }
    // The first that has it; one whose own bases are not all known may have it too.
    let mut found = None;
    for id in listed {
      if self.stdlib.class_defines(id, attr)? {
        found = Some(id);
        break;
      }
    }
    let crate::stubs::StubItem::Class { source, class: stub_class, .. } = &*self.stdlib.get(found?) else {
      return None;
    };
    match self.stdlib.instance_member_at(source, stub_class, attr).0 {
      crate::stubs::InstanceMember::Method(crate::stubs::StubItem::Function {
        name,
        source,
        signatures,
        skips_first,
        ..
      }) => Some(self.stdlib.value(crate::stubs::StubItem::Function {
        name,
        source,
        signatures,
        skips_first,
        bindings: Vec::new(),
        receiver: Some(object.clone()),
      })),
      _ => None,
    }
  }

  /// Whether the class may inherit from classes not seen: it or a base is opaque for a reason
  /// other than answering for attributes it does not have.
  pub(super) fn bases_hidden(&self, class: usize) -> bool {
    let info = &self.classes[class];
    info.opaque || info.mro.iter().any(|base| self.classes[*base].opaque)
  }
}
