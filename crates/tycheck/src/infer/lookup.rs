//! What an object has under a name, by the state as it is: nothing is run to find out, and
//! nothing is reported.

use super::*;

impl<'m> TyCheck<'m> {
  /// Where `attr`, found to be `found`, is set on some paths only by a class that `class`
  /// inherits from, and by another after it: whether reading it surely gives something.
  pub(super) fn surely_inherited(&self, class: usize, attr: &str, found: &Ty) -> Option<bool> {
    if *found != Ty::External {
      return None;
    }
    let each = self.inherited_on_some_paths(class, attr)?;
    Some(!each.iter().any(|held| *held == Ty::Absent || is_property(held) || self.has_own_get(held)))
  }

  /// Whether `held`, or something it may be, is an object of a class that defines a `__get__`
  /// of the project's.
  pub(super) fn has_own_get(&self, held: &Ty) -> bool {
    match held {
      Ty::Union(members) => members
        .iter()
        .any(|member| is_property(member) || self.has_own_get(member)),
      held => self
        .class_of(held)
        .is_some_and(|of| matches!(self.class_attribute(of, "__get__"), Some(Ty::Function { .. }))),
    }
  }

  /// Whether `object` has attribute `attr`, when that is certain either way.
  pub(super) fn has_attribute(&self, object: &Ty, attr: &str) -> Option<bool> {
    // Every object has its class, whatever else it has or answers for, unless its class
    // answers every read itself (`__getattribute__`).
    if attr == "__class__"
      && let Some(class) = object.instance_class()
      && !self.classes[class].reads_hooked
    {
      return Some(true);
    }
    if let Some(held) = self.perhaps_inheriting(object) {
      return self.is_method_of_declared(held, attr).then_some(true);
    }
    let held = self.load(object);
    match &held {
      Ty::Instance {
        class,
        attrs,
        partial,
        ..
      } => {
        let info = &self.classes[*class];
        if info.reads_hooked {
          None
        } else if attrs
          .get(attr)
          .is_some_and(|held| held.without_absent().is_none())
        {
          Some(true)
        } else if let Some(found) = self.class_attribute(*class, attr) {
          // Set on the class on some paths only, or one of what it was given under names not
          // known: there or not.
          if found.without_absent().is_some() {
            return None;
          }
          // A descriptor whose `__get__` is the project's, which may raise `AttributeError`
          // (data model 3.3.2.2): `hasattr` is what reading it does.
          if self.has_own_get(found) {
            return None;
          }
          if let Some(sure) = self.surely_inherited(*class, attr, found) {
            return sure.then_some(true);
          }
          // An unknown value on a class that has been changed may be one it was given on a
          // path, or by a file, that is not this one.
          (*found != Ty::External || !self.is_opaque(*class)).then_some(true)
        } else if self.is_opaque(*class)
          || *partial
          // Every object has `object`'s; any other its class and bases do not give it, it lacks.
          || is_dunder(attr) && !self.object_lacks(attr)
          || info.mro.iter().any(|base| self.classes[*base].set_by_name)
          // Set on some paths, not on others.
          || attrs.contains_key(attr)
        {
          None
        } else {
          Some(false)
        }
      }
      // `None` has the attributes every object has, those its type defines, and no others.
      Ty::None if !is_dunder(attr) || self.type_lacks("types", "NoneType", attr) => Some(false),
      // Each of several: known when it is the same for every one.
      Ty::Union(members) => {
        let mut each = members
          .iter()
          .map(|member| self.has_attribute(member, attr));
        let first = each.next()??;
        each.all(|known| known == Some(first)).then_some(first)
      }
      // A function of the project's has the attributes every function has, and what is
      // assigned on it: none, unless something in the project assigns one so, or it was
      // handed to code not followed, which may give it any. (Python 2's `func_name` and the
      // like are not said of.)
      Ty::Function { .. } | Ty::BoundMethod { .. } => {
        let function: &Ty = match &held {
          Ty::BoundMethod { function, .. } => function,
          function => function,
        };
        let Ty::Function { id, .. } = function else {
          return None;
        };
        if self.functions[*id].cached && matches!(attr, "cache_clear" | "cache_info") {
          return Some(true);
        }
        if is_dunder(attr) {
          let (module, name, own): (_, _, &[&str]) = match &held {
            Ty::BoundMethod { .. } => ("types", "MethodType", &["__self__", "__func__"]),
            _ => ("types", "FunctionType", &[]),
          };
          // What `lru_cache` makes is of a type of its own.
          if self.functions[*id].cached {
            return None;
          }
          // On every version of Python, 2 too.
          if FUNCTION_ATTRIBUTES.contains(&attr) || own.contains(&attr) {
            return Some(true);
          }
          // A bound method answers with what its function has (3.2, "Instance methods").
          if !self.type_lacks(module, name, attr) || !self.type_lacks("types", "FunctionType", attr) {
            return None;
          }
        }
        // What only a type is asked for (3.3.12, "Special method lookup"): set on a function it does
        // nothing, so code that is not followed is not taken to have set it.
        let set_by_none = ASKED_OF_TYPES.contains(&attr)
          && !self.assigned.not_on_self.contains(attr)
          && !self.assigned.special_in_strings.contains(attr);
        let unseen = self.function_attrs_unseen(&held) || self.functions[*id].released;
        if set_by_none && unseen {
          return Some(false);
        }
        // What is set on it is in its `__dict__`: anything set on it went there, or left what it
        // has not known (`attrs_lost`).
        let known_dict = match self.function_dict_has(&held, attr) {
          Some(Some(true)) => return Some(true),
          Some(None) => return None,
          Some(Some(false)) => true,
          None => false,
        };
        let info = &self.functions[*id];
        (!attr.starts_with("func_")
          && !info.released
          && !info.attrs_lost
          && !info.altered
          && (known_dict || !self.assigned.not_on_self.contains(attr)))
        .then_some(false)
      }
      // A class: what it, its bases or its metaclass define.
      Ty::Class { id, .. } => {
        if self.classes[*id].reads_hooked {
          None
        } else if self.class_lacks(*id, attr) {
          Some(false)
        } else {
          match self.class_attribute(*id, attr) {
            // Set on some path and not on another.
            Some(found) if found.without_absent().is_some() => None,
            // Its `__get__` is asked for a class too, and may raise (3.3.2.3).
            Some(found) if self.has_own_get(found) => None,
            Some(found) if let Some(sure) = self.surely_inherited(*id, attr, found) => sure.then_some(true),
            Some(found) if *found != Ty::External || !self.is_opaque(*id) => Some(true),
            _ => None,
          }
        }
      }
      // A module of the project: what it has bound so far, or its `__getattr__` answers.
      Ty::Module(module) => self.module_has(module, attr),
      // A `property` object has no `__dict__`: what its type defines, and nothing else. A
      // `staticmethod` or `classmethod` object has one, as a function has (from Python 3.10):
      // what its type defines, and what is set on it, which is nothing unless the project
      // assigns the name on something other than `self`, or the function it holds went to code
      // not followed, which may have had the object too.
      Ty::Descriptor(kind, function) if !is_dunder(attr) => {
        let type_name = match kind {
          DescriptorKind::Property(..) => "property",
          DescriptorKind::Static => "staticmethod",
          DescriptorKind::Class => "classmethod",
          DescriptorKind::Cached => return None,
        };
        let crate::stubs::StubItem::Class { source, class, .. } =
          self.stdlib.class_named("builtins", type_name)?
        else {
          return None;
        };
        match self.stdlib.instance_member(&source, class, attr) {
          crate::stubs::InstanceMember::Missing => {}
          crate::stubs::InstanceMember::Unknown => return None,
          _ => return Some(true),
        }
        let nothing_set = match kind {
          DescriptorKind::Property(..) => true,
          _ => {
            !self.assigned.not_on_self.contains(attr)
              && matches!(&**function, Ty::Function { id, .. } if {
                let info = &self.functions[*id];
                !info.released && !info.attrs_lost && !info.altered
              })
          }
        };
        nothing_set.then_some(false)
      }
      // A builtin value, or an object of a class of the standard library, its stub says
      // lacks it (`hasattr("s", "contribute_to_class")`): it cannot be given one.
      Ty::Str(_) | Ty::StrAround(_)
      | Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(Some(_))
      | Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
        if !PY2_SPECIAL.contains(&attr) && !UNLISTED_SPECIAL.contains(&attr) && self.stub_lacks(object, attr).is_some() =>
      {
        Some(false)
      }
      // Each can be gone through (3.3.7). A string too, but not by this name on Python 2.
      Ty::List(..) | Ty::Set(..) | Ty::Dict { .. } | Ty::Tuple(_) | Ty::TupleOf(_) if attr == crate::ty::ITER => Some(true),
      // A builtin class (`object`, `int`), which cannot be given attributes (data model 3.2):
      // what its stub and `type`'s say it has, and no more. Not what Python 2's has.
      Ty::Stub(stub)
        if !is_dunder(attr)
          && let Some(own) = stub.name.strip_prefix("builtins.")
          && !PY2_METHODS.iter().any(|(owner, method)| *owner == own && *method == attr)
          && self.stub_lacks(object, attr).is_some() =>
      {
        Some(false)
      }
      // What `len()` and a subscript ask the type for (3.3.7): a builtin value has it as its type
      // does (an iterator has neither).
      _ if matches!(attr, "__len__" | "__getitem__") => self.has_item_method(&held, attr),
      _ => None,
    }
  }

  /// Whether the objects of a class of the standard library lack the special name `attr`, as its
  /// stub says, on Python 2 too.
  fn type_lacks(&self, module: &str, class: &str, attr: &str) -> bool {
    let Some(crate::stubs::StubItem::Class { source, class, .. }) = self.stdlib.class_named(module, class) else {
      return false;
    };
    !PY2_SPECIAL.contains(&attr)
      && !UNLISTED_SPECIAL.contains(&attr)
      && matches!(
        self.stdlib.instance_member(&source, class, attr),
        crate::stubs::InstanceMember::Missing
      )
  }

  /// What looking up `attr` on `receiver` gives for the class-level value `found`: a method
  /// bound to the receiver, or the value itself.
  /// What reading a class attribute holding `found` gives, through `receiver`. Inside a
  /// function definition a value the class holds now is not to be relied on: the body runs
  /// later.
  pub(super) fn class_value(&self, receiver: &Ty, found: &Ty) -> Ty {
    match found {
      Ty::Function { .. } | Ty::Class { .. } => Self::bind_method(receiver, found),
      // One of several, each read as it would be: a function the class may hold is bound
      // all the same.
      Ty::Union(members) => Ty::union(members.iter().map(|member| self.class_value(receiver, member))),
      // An object of a class of the standard library that defines `__get__`: a descriptor,
      // whose `__get__` gives what reading it through an object gives (3.3.2.3), not the
      // object itself. What that is, is not followed here.
      held if self.stub_descriptor(held) => Ty::External,
      Ty::Descriptor(kind, function) => {
        let class = self.class_of(receiver).map(|id| Ty::Class {
          id,
          name: self.class_name(id).into(),
        });
        Self::through_descriptor(*kind, function, class)
      }
      value if self.scope.is_forgetting() => value.forgotten(),
      value => value.clone(),
    }
  }

  /// What reading an attribute gives when the class holds a descriptor of `kind` around
  /// `function` under its name, read through `class` or an object of it. A property is read
  /// where the read can run its getter; anywhere else nothing is said of it.
  pub(super) fn through_descriptor(kind: DescriptorKind, function: &Ty, class: Option<Ty>) -> Ty {
    match (kind, class) {
      (DescriptorKind::Static, _) => function.clone(),
      (DescriptorKind::Class, Some(class)) => Ty::BoundMethod {
        receiver: Box::new(class),
        function: Box::new(function.clone()),
      },
      _ => Ty::External,
    }
  }

  /// For `super(class, obj).attr`, where the first class after `class` in the order of `obj`'s
  /// class that has `attr` holds a property there: `obj`, and the property's getter, which
  /// `super` calls with `obj` (builtin `super`, data model 3.3.2.3).
  pub(super) fn super_property_getter(&self, object: &Ty, attr: &str) -> Option<(Ty, Ty)> {
    let Ty::Super { class, receiver } = object else {
      return None;
    };
    let actual = self.class_of(receiver)?;
    let found = self.classes[actual]
      .mro
      .iter()
      .skip_while(|c| *c != class)
      .skip(1)
      .find_map(|class| self.classes[*class].attrs.get(attr))?;
    match found {
      Ty::Descriptor(DescriptorKind::Property(..), getter) => Some(((**receiver).clone(), (**getter).clone())),
      _ => None,
    }
  }

  /// Function `id` as a value, as its `def` last made it, or `None` for no function.
  pub(super) fn function_or_none(&self, id: Option<usize>) -> Ty {
    match id {
      Some(id) => self.function_values.get(&id).cloned().unwrap_or(Ty::External),
      None => Ty::None,
    }
  }

  fn accessor(&self, accessor: crate::ty::Accessor) -> Ty {
    match accessor {
      crate::ty::Accessor::Unseen => Ty::External,
      accessor => self.function_or_none(accessor.function()),
    }
  }

  /// The name `class` was defined under.
  pub(super) fn class_name(&self, class: usize) -> String {
    self.classes[class].name.clone()
  }

  /// What reading the property `attr` with getter `getter` on `object` gives: the getter
  /// runs, and, where it may raise `AttributeError`, so may the class's `__getattr__`.
  pub(super) fn read_property(&mut self, object: &Ty, attr: &str, getter: &Ty) -> Ty {
    let Ty::Function { id, .. } = getter else {
      return Ty::External;
    };
    let id = *id;
    // A declared object may be of a subclass with another getter, which gives what this one is
    // declared to, whatever has been written into it.
    if self.scope.heap.is_of_declared_class(object) {
      self.run_unseen(id);
      return self.unseen_return(id, false);
    }
    self.or_getattr(object, attr, |this| {
      match this.call_value(id, vec![object.clone()]) {
        Some(value) => value,
        None => {
          this.run_unseen(id);
          this.escape(object);
          this.unseen_return(id, false)
        }
      }
    })
  }

  /// `read`, which reads `attr` from `object` through a property's getter or a descriptor's
  /// `__get__`: where what it runs may raise `AttributeError` (it never returns, or reaches a
  /// `raise` that may be one) and the object's class has a `__getattr__` of the project's,
  /// Python answers with that instead (3.3.2), on a path of its own, joined with the read's.
  /// (`AttributeError` raised by code not followed, or by a failing operation rather than a
  /// `raise`, is not looked for.)
  pub(super) fn or_getattr(
    &mut self,
    object: &Ty,
    attr: &str,
    read: impl FnOnce(&mut Self) -> Ty,
  ) -> Ty {
    let hook = match self.load(object) {
      Ty::Instance { class, .. } if !is_dunder(attr) && !self.classes[class].reads_hooked => {
        match self.class_attribute(class, "__getattr__") {
          Some(Ty::Function { id, .. }) => Some(*id),
          _ => None,
        }
      }
      _ => None,
    };
    let Some(hook) = hook else {
      return read(self);
    };
    let (value, raised) = self.with(|this| &mut this.raising.raised, Some(Vec::new()), read);
    if value != Ty::Never && raised.iter().flatten().all(|kind| *kind == Raised::Other) {
      return value;
    }
    let returned = self.scope.clone();
    let answered = self
      .call_value(hook, vec![object.clone(), Ty::Str(Some(attr.into()))])
      .unwrap_or(Ty::External);
    if value == Ty::Never {
      return answered;
    }
    let fallen_back = std::mem::replace(&mut self.scope, returned);
    self.scope.merge_as(fallen_back, Cause::Ordinary(self.depth()));
    self.scope.leave_conditions(self.depth());
    Ty::union([value, answered])
  }

  /// Whether `value`, a value a class holds, is an object of a class of the standard library
  /// that defines `__get__`: a descriptor that answers reads through the class's objects.
  pub(super) fn stub_descriptor(&self, value: &Ty) -> bool {
    let Ty::StubInstance(stub, _) = self.scope.heap.load(value) else {
      return false;
    };
    let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
      return false;
    };
    !matches!(
      self.stdlib.instance_member(source, class, "__get__"),
      crate::stubs::InstanceMember::Missing
    )
  }

  /// Whether an object of type `declared`, or one it may be, held by a class answers reads through
  /// the class's objects: its class has `__get__` (3.3.2.2), or says so to type checkers.
  pub(super) fn answers_reads(&self, declared: &Ty) -> bool {
    match declared {
      Ty::Union(members) => members.iter().any(|member| self.answers_reads(member)),
      Ty::Instance { class, .. } => {
        self.class_attribute(*class, "__get__").is_some()
          || self.classes[*class].mro.iter().any(|base| self.classes[*base].says_get)
      }
      other => self.stub_descriptor(other),
    }
  }

  /// Whether `value`, held by a class, is or may be an object whose own class, one of the
  /// project's, has a `__get__` of its own, which answers reads through the class too.
  pub(super) fn read_by_get_through_class(&self, value: &Ty) -> bool {
    match value {
      Ty::Union(members) => members.iter().any(|member| self.read_by_get_through_class(member)),
      other => other
        .undeclared()
        .0
        .instance_class()
        .is_some_and(|class| self.class_attribute(class, "__get__").is_some()),
    }
  }

  /// The function of the `functools.cached_property` that reading `attr` on `object` runs:
  /// the class holds one under the name, and the object has no value of its own under it yet,
  /// which, the descriptor not being a data descriptor, would come first.
  pub(super) fn cached_getter(&self, object: &Ty, attr: &str) -> Option<Ty> {
    let Ty::Instance { class, attrs, .. } = self.load(object) else {
      return None;
    };
    if self.classes[class].reads_hooked || attrs.contains_key(attr) {
      return None;
    }
    match self.class_attribute(class, attr)? {
      Ty::Descriptor(DescriptorKind::Cached, function) => Some((**function).clone()),
      _ => None,
    }
  }

  /// Reading `attr` through `object` where it is a `functools.cached_property` of `getter`:
  /// the function is called with the object, and what it gives is kept in the object's
  /// `__dict__` under the name, where the next read finds it.
  pub(super) fn read_cached(&mut self, object: &Ty, attr: &str, getter: &Ty) -> Ty {
    let value = self.read_property(object, attr, getter);
    if value != Ty::Never && !self.scope.heap.is_declared(object) {
      self.write_attribute(object, attr, &value, true);
    }
    value
  }

  /// The getter of the property that reading `attr` on `object` goes through, if the class
  /// of `object` has one under that name. A property comes before what the object itself has.
  pub(super) fn property_getter(&self, object: &Ty, attr: &str) -> Option<Ty> {
    // Read from a class, a property of its metaclass, which comes before what the class has.
    if let Ty::Class { id, .. } = object {
      return match self.metaclass_data_descriptor(*id, attr)? {
        Ty::Descriptor(DescriptorKind::Property(..), getter) => Some(*getter),
        _ => None,
      };
    }
    let Ty::Instance { class, .. } = self.load(object) else {
      return None;
    };
    if self.classes[class].reads_hooked {
      return None;
    }
    match self.class_attribute(class, attr)? {
      Ty::Descriptor(DescriptorKind::Property(..), getter) => Some((**getter).clone()),
      _ => None,
    }
  }

  pub(super) fn bind_method(receiver: &Ty, found: &Ty) -> Ty {
    match found {
      function @ Ty::Function { .. } => Ty::BoundMethod {
        receiver: Box::new(receiver.clone()),
        function: Box::new(function.clone()),
      },
      value => value.clone(),
    }
  }

  /// The type of `object.attr`, or `None` when `object` certainly has no such attribute.
  /// Whether the base `expr` of a class statement is worked out where the statement is, not
  /// named: something other than a name or a chain of attributes of one, or one whose name is
  /// a variable of the function the statement is in. A name bound in a module (a class
  /// imported from a library not followed, say) is a class from outside, not one of the
  /// project's.
  pub(super) fn base_worked_out_here(&self, expr: ExprId) -> bool {
    let mut at = expr;
    loop {
      match &self.module.exprs[at] {
        Expr::Attribute { object, .. } => at = *object,
        Expr::Name(name) => {
          return self.fn_stack.len() > 1 && self.scope.current_frame().vars.contains_key(name.as_str());
        }
        _ => return true,
      }
    }
  }

  /// What `__name__` of function `id` of the project holds: the name its definition has,
  /// unless something may have given it another: a write of `__name__` on it that was
  /// followed, `functools.wraps`, or code not followed that has hold of it.
  /// The `__dict__` of the function `ty` is, or of the function of the method `ty` is,
  /// where it is known which run of its `def` made it.
  pub(super) fn function_dict(ty: &Ty) -> Option<ObjectRef> {
    match ty {
      Ty::Function { dict, .. } => *dict,
      Ty::BoundMethod { function, .. } => Self::function_dict(function),
      _ => None,
    }
  }

  /// Whether code not followed may have set or deleted attributes on the function `ty` is (or
  /// the function of the method `ty` is): it was handed to such code, or held by a module that
  /// was.
  pub(super) fn function_attrs_unseen(&self, ty: &Ty) -> bool {
    match ty {
      Ty::Function { id, .. } => self.functions[*id].released || self.functions[*id].attrs_lost,
      Ty::BoundMethod { function, .. } => self.function_attrs_unseen(function),
      _ => false,
    }
  }

  /// What the `__dict__` of the function `ty` is (or of the function of the method `ty` is)
  /// holds under `attr`: what was set there, on every path or on some (then the read raises
  /// `AttributeError` on the others). `None` where it does not say: nothing is there, or what
  /// it holds is not known.
  pub(super) fn function_dict_entry(&self, ty: &Ty, attr: &str) -> Option<Ty> {
    let dict = Self::function_dict(ty)?;
    if self.function_attrs_unseen(ty) {
      return Some(Ty::External);
    }
    let contents = self.scope.heap.contents(dict);
    match contents.entries() {
      Some(entries) => entries
        .get(&ty::Key::Str(attr.into()))
        .map(|entry| entry.value.clone()),
      // Given up on: anything may have been set there.
      None => Some(Ty::External),
    }
  }

  /// Whether the `__dict__` of the function `ty` is (see [`TyCheck::function_dict_entry`])
  /// holds `attr`, as far as known: certainly, on some paths only (`None`), or not at all.
  pub(super) fn function_dict_has(&self, ty: &Ty, attr: &str) -> Option<Option<bool>> {
    let dict = Self::function_dict(ty)?;
    if self.function_attrs_unseen(ty) {
      return Some(None);
    }
    let contents = self.scope.heap.contents(dict);
    Some(match contents.entries() {
      Some(entries) => match entries.get(&ty::Key::Str(attr.into())) {
        Some(entry) if entry.present => Some(true),
        Some(_) => None,
        None => Some(false),
      },
      None => None,
    })
  }

  pub(super) fn function_name(&self, id: usize) -> Ty {
    let info = &self.functions[id];
    match info.renamed || info.released {
      true => Ty::External,
      false => Ty::Str(Some(info.def.name.clone().into())),
    }
  }

  /// `type.__new__`, as its stub says, as a value: the static method that makes a class.
  pub(super) fn type_new_value(&self) -> Option<Ty> {
    match self.stdlib.class_named("builtins", "type")? {
      crate::stubs::StubItem::Class {
        name,
        source,
        module,
        class,
      } => self
        .stdlib
        .class_member(&source, module, &name, class, "__new__")
        .map(|member| self.stdlib.value(member)),
      crate::stubs::StubItem::Function { .. } => None,
    }
  }

  /// What `object` has of its own where it is a dict of a class the standard library builds on
  /// `dict`; where it stands for one of several, what those have between them.
  pub(super) fn dict_kind(&self, object: ObjectRef) -> Option<super::DictKind> {
    if self.dict_kinds.is_empty() || object.kind != ObjectKind::Dict {
      return None;
    }
    if let Some(kind) = self.dict_kinds.get(&object.id) {
      return Some(kind.clone());
    }
    let unknown = super::DictKind {
      class: None,
      factory: None,
    };
    let kinds: Vec<Option<&super::DictKind>> = match self.scope.heap.stands_for(object) {
      Some(each) => each.iter().map(|id| self.dict_kinds.get(id)).collect(),
      None => return Some(unknown),
    };
    if kinds.iter().all(Option::is_none) {
      return None;
    }
    let each = kinds.into_iter().map(|kind| kind.cloned().unwrap_or_else(|| unknown.clone()));
    each.reduce(|one, other| one.join(&other))
  }

  /// The class of the dict `object` is, where it is of one the standard library builds on
  /// `dict` (see `TyCheck::dict_kinds`): `None` for a `dict`, or anything else; `Some(None)`
  /// for one whose class is not known.
  pub(super) fn dict_class(&self, object: &Ty) -> Option<Option<Ty>> {
    let Ty::Ref(object) = object.undeclared().0 else {
      return None;
    };
    let kind = self.dict_kind(*object)?;
    Some(kind.class.and_then(|name| {
      let (module, class) = name.rsplit_once('.')?;
      let class = self.stdlib.class_named(module, class)?;
      Some(self.stdlib.value(class))
    }))
  }

  /// The class `value` is, where it may as well be one that inherits from it: `cls`, in a body gone
  /// through as it is declared. Elsewhere a class that is not proven is still that class.
  pub(super) fn perhaps_inheriting<'t>(&self, value: &'t Ty) -> Option<&'t Ty> {
    match value {
      Ty::Declared(held) if self.declared.now && matches!(**held, Ty::Class { .. }) => Some(held),
      _ => None,
    }
  }

  /// Whether `attr` of `class`, a class taken on trust to be that or one that inherits from it, is a
  /// method, which is taken to be the one `class` has. Anything else another may have instead, and
  /// may have what `class` does not.
  pub(super) fn is_method_of_declared(&self, class: &Ty, attr: &str) -> bool {
    let Ty::Class { id, .. } = class else {
      return false;
    };
    let method = match self.class_attribute(*id, attr) {
      Some(Ty::Descriptor(kind, _)) => matches!(kind, DescriptorKind::Static | DescriptorKind::Class),
      found => matches!(found, Some(Ty::Function { .. })),
    };
    method && self.metaclass_data_descriptor(*id, attr).is_none()
  }

  /// The class of `object`, an instance of a class of the project that was given up on: its
  /// class is still known (only assigning `__class__` changes that, and the project does not).
  pub(super) fn given_up_instance_class(&self, object: &Ty) -> Option<usize> {
    match object {
      Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) if !self.assigned.class_reassigned && !self.classes[*class].reads_hooked => Some(*class),
      _ => None,
    }
  }

  pub(super) fn lookup_attribute(&self, object: &Ty, attr: &str) -> Option<Ty> {
    if let Some(held) = self.perhaps_inheriting(object)
      && !self.is_method_of_declared(held, attr)
    {
      return Some(Ty::External);
    }
    // Not there on some path (a class attribute set on one path only): there the read
    // raises, and elsewhere it is what was there.
    self
      .lookup_attribute_held(object, attr)
      .map(|found| found.without_absent().unwrap_or(found))
  }

  /// [`TyCheck::lookup_attribute`], with what may not be there kept as [`Ty::Absent`].
  pub(super) fn lookup_attribute_held(&self, object: &Ty, attr: &str) -> Option<Ty> {
    // A method is bound to the object itself, not to a copy of what it holds.
    let held = self.load(object);
    // A dict of a class built on `dict`: its class, and a `defaultdict`'s factory, `None`
    // where it was given none.
    if let Some(class) = self.dict_class(object) {
      match attr {
        "__class__" => return Some(class.unwrap_or(Ty::External)),
        "default_factory" if let Ty::Ref(dict) = object.undeclared().0 => {
          if let Some(kind) = self.dict_kind(*dict)
            && kind.class == Some("collections.defaultdict")
          {
            return Some(kind.factory.unwrap_or(Ty::None));
          }
        }
        _ => {}
      }
    }
    // An object built on `classmethod` or `staticmethod`: its `__func__` is the function it
    // holds, unless a class of the project defines the name.
    if attr == "__func__"
      && let Ty::Instance { class, attrs, .. } = &held
      && self.classes[*class].wraps_function.is_some()
      && !self.classes[*class].reads_hooked
      && self.class_attribute(*class, attr).is_none()
    {
      return Some(attrs.get(HELD_FUNCTION).cloned().unwrap_or(Ty::External));
    }
    // An object whose contents were forgotten is still of its class, and its methods are
    // still the class's: what it holds of its own hides values, not methods.
    // What `functools.partial` made: the function it calls and the arguments it calls it with
    // first. Its `keywords` is a dict of its own, which is not followed.
    if let Ty::Made(stub, made_with) = &held
      && &*stub.name == "functools.partial"
      && matches!(attr, "func" | "args")
    {
      let (function, args, _) = call::partial_parts((**made_with).clone());
      return Some(if attr == "func" { function } else { Ty::Tuple(args) });
    }
    if held == Ty::External
      && !self.assigned.class_reassigned
      && let Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) = object
      && !self.classes[*class].reads_hooked
      && attr == "__class__"
    {
      return Some(self.class_as_value(*class));
    }
    // Calling the object looks `__call__` up on its type, not on the object (data model 3.3.10).
    if held == Ty::External
      && !self.assigned.class_reassigned
      && let Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) = object
      && !self.classes[*class].reads_hooked
      && (!is_dunder(attr) || attr == crate::ty::CALL)
    {
      return Some(match self.class_attribute(*class, attr) {
        Some(found @ Ty::Function { .. }) => {
          self.note_perhaps_hidden(object);
          self.class_value(object, found)
        }
        _ => Ty::External,
      });
    }
    match &held {
      Ty::Instance {
        class,
        name: _,
        attrs,
        partial,
        ..
      } => self.held_by_instance(object, *class, attrs, *partial, attr),
      // Through the class itself a method is a plain function: `Base.method(self, ...)`.
      // Classes have attributes of their own too (`__name__`, `mro`), so a miss is not an error.
      // These take the class, not an instance, without being marked as class methods.
      // What made a class, or the class of a builtin value (3.3.3.3), unless a metaclass of
      // the project answers for it.
      Ty::Class { id, .. }
        if attr == "__class__"
          && self.metaclass_data_descriptor(*id, attr).is_none()
          && let Some(class) = self.class_of_value(&held) =>
      {
        Some(class)
      }
      Ty::Stub(_)
      | Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Range(_)
        if attr == "__class__"
          && let Some(class) = self.class_of_value(&held) =>
      {
        Some(class)
      }
      Ty::Class { .. } if IMPLICIT_CLASS_METHODS.contains(&attr) => Some(Ty::External),
      Ty::Class { id, .. } if self.class_lacks(*id, attr) => None,
      // A data descriptor of its metaclass comes first: a property's getter is run where the
      // read is (see `property_getter`), anything else is not followed.
      Ty::Class { id, .. } if self.metaclass_data_descriptor(*id, attr).is_some() => {
        Some(Ty::External)
      }
      Ty::Class { id, .. } => Some(self.read_through_class(&held, *id, attr)),
      Ty::Super { class, receiver } if let Some(after) = self.super_class_order(*class, receiver) => self.held_after_in_class(receiver, &after, attr),
      Ty::Super { class, receiver } => self.held_after_in_object(receiver, *class, attr),
      // A function of the project's is named what its definition is (`<lambda>` for a
      // lambda), unless something gave it another name (see `function_name`).
      Ty::Function { id, .. } if attr == "__name__" => Some(self.function_name(*id)),
      // What `functools.lru_cache` wraps, under the name it gives it.
      Ty::Function { id, .. } if attr == "__wrapped__" && self.functions[*id].cached => {
        Some(object.clone())
      }
      // What is set on a function is in its `__dict__`, read through the function or a method
      // bound to it.
      Ty::Function { .. } | Ty::BoundMethod { .. }
        if !FUNCTION_SLOTS.contains(&attr)
          && let Some(found) = self.function_dict_entry(&held, attr) =>
      {
        Some(found)
      }
      Ty::BoundMethod { function, .. }
        if attr == "__name__" && matches!(**function, Ty::Function { .. }) =>
      {
        let Ty::Function { id, .. } = &**function else {
          unreachable!()
        };
        Some(self.function_name(*id))
      }
      // What a descriptor object holds: a property's functions, a static or class method's,
      // a `cached_property`'s (builtin `property`, `staticmethod`, `classmethod`).
      Ty::Descriptor(kind, function) => Some(match (kind, attr) {
        (DescriptorKind::Property(..), "fget") => (**function).clone(),
        (DescriptorKind::Property(setter, _), "fset") => self.accessor(*setter),
        (DescriptorKind::Property(_, deleter), "fdel") => self.accessor(*deleter),
        (DescriptorKind::Static | DescriptorKind::Class, "__func__") => (**function).clone(),
        (DescriptorKind::Cached, "func") => (**function).clone(),
        _ => Ty::External,
      }),
      // A coroutine: what its class has, and nothing else.
      Ty::Made(stub, _) if object.is_coroutine() => {
        let made = Ty::StubInstance(stub.clone(), Vec::new());
        match is_dunder(attr) || self.stub_lacks(&made, attr).is_none() {
          true => Some(self.stub_instance_attribute(stub, &[], attr)),
          false => None,
        }
      }
      // `None` has only the attributes every object has, declared to be there too.
      Ty::None if !is_dunder(attr) => None,
      Ty::Declared(inner) if **inner == Ty::None && !is_dunder(attr) => None,
      Ty::Duck(attrs) => Some(attrs.get(attr).map_or(Ty::External, |attr| attr.ty.clone())),
      Ty::Module(module) if self.module_lacks(module, attr) => None,
      Ty::Module(module) => Some(self.module_attribute(module, attr)),
      // What an object of a class of the standard library has, as its stub says.
      Ty::StubInstance(stub, arguments) => {
        // A slice made by code followed holds its bounds as they were given.
        if let Some([start, stop, step]) = self.bounds_held(object) {
          match attr {
            "start" => return Some(start),
            "stop" => return Some(stop),
            "step" => return Some(step),
            _ => {}
          }
        }
        Some(self.stub_instance_attribute(stub, arguments, attr))
      }
      // A string's methods are `str`'s, as its stub declares them (what a string written out
      // gives is worked out where the method is called: see `fold_str_method`).
      Ty::Str(_) | Ty::StrAround(_) if !is_dunder(attr) => Some(match self.stub_object("builtins", "str") {
        Ty::StubInstance(stub, arguments) => self.stub_instance_attribute(&stub, &arguments, attr),
        _ => Ty::External,
      }),
      // A class method or static method of a class of the standard library.
      Ty::Stub(stub) => Some(match &*self.stdlib.get(stub.id) {
        crate::stubs::StubItem::Class {
          name,
          source,
          module,
          class,
        } => self
          .stdlib
          .class_member(source, module, name, class, attr)
          .map_or(Ty::External, |member| self.stdlib.value(member)),
        crate::stubs::StubItem::Function { .. } => Ty::External,
      }),
      Ty::Union(members) => {
        let found: Vec<Ty> = members
          .iter()
          .filter_map(|member| self.lookup_attribute(member, attr))
          .collect();
        if found.is_empty() {
          None
        } else if found.len() < members.len() && !members.iter().any(|member| member.undeclared().0 == &Ty::None) {
          // Missing on some paths only. Paths are often correlated in ways we do not track, so
          // this is not reported.
          Some(Ty::External)
        } else {
          // Where one of them is `None`, which has none of it, the read raises on those paths
          // (3.3.2): it gives what the others have where it goes on. That it may raise is not
          // reported (see `type::maybe-missing-attribute`).
          Some(Ty::union(found))
        }
      }
      // TODO: attributes of builtin types and of classes themselves.
      _ => Some(Ty::External),
    }
  }

  /// What an object of a class of the project has under `attr`: its own, or its class's (3.3.2).
  fn held_by_instance(
    &self,
    object: &Ty,
    class: usize,
    attrs: &IndexMap<String, Ty>,
    partial: bool,
    attr: &str,
  ) -> Option<Ty> {
    if self.classes[class].reads_hooked {
      return Some(Ty::External);
    }
    if attr == "__class__" {
      return Some(self.class_as_value(class));
    }
    // A property answers before anything the object has under the name. Its getter is
    // run where the attribute is read; here, nothing is said of what it gives.
    if let Some(Ty::Descriptor(DescriptorKind::Property(..), _)) =
      self.class_attribute(class, attr)
    {
      return Some(Ty::External);
    }
    if let Some(ty) = attrs.get(attr) {
      // Not set on some path: there, the read finds what the class has, or raises.
      let Some(present) = ty.without_absent() else {
        return Some(ty.clone());
      };
      return Some(match self.class_attribute(class, attr) {
        Some(found) => Ty::union([present, self.class_value(object, found)]),
        None if self.is_opaque(class) || is_dunder(attr) => {
          Ty::union([present, Ty::External])
        }
        None => present,
      });
    }
    match self.class_attribute(class, attr) {
      // The object may have an attribute of its own under the name, which hides a value
      // the class has (though not, as far as the checker follows, a method: a function, a
      // `staticmethod` or a `classmethod`, each a descriptor without `__set__`, 3.3.2.2).
      Some(found)
        if partial
          && !matches!(
            found,
            Ty::Function { .. } | Ty::Descriptor(DescriptorKind::Static | DescriptorKind::Class, _)
          ) =>
      {
        Some(Ty::External)
      }
      // A method gives objects something else under the name, which is found first.
      Some(_) if partial && self.hidden_by_own(class, attr) => Some(Ty::External),
      Some(found) => {
        if partial {
          self.note_perhaps_hidden(object);
        }
        Some(self.class_value(object, found))
      }
      None if !is_dunder(attr)
        && let Some(method) = self.library_method(object, class, attr) =>
      {
        Some(method)
      }
      None if self.is_opaque(class) || partial || is_dunder(attr) => Some(Ty::External),
      None => None,
    }
  }

  /// What reading `attr` through the class `id`, which is `held`, gives (3.3.2.3).
  fn read_through_class(&self, held: &Ty, id: usize, attr: &str) -> Ty {
    match self.class_attribute(id, attr) {
    // A property, or a `cached_property`, read through its class is itself (3.3.2.3).
    Some(found @ Ty::Descriptor(DescriptorKind::Property(..) | DescriptorKind::Cached, _)) => {
      found.clone()
    }
    Some(Ty::Descriptor(kind, function)) => {
      Self::through_descriptor(*kind, function, Some(held.clone()))
    }
    // An object of another descriptor's class: what its `__get__` gives for the class
    // (3.3.2.2), not the object.
    Some(value) if self.read_by_get_through_class(value) => Ty::External,
    Some(value) if self.scope.is_forgetting() && !matches!(value, Ty::Function { .. }) => {
      value.forgotten()
    }
    Some(function @ Ty::Function { id, .. }) => {
      // Reached through the class, it can be called on anything at all.
      self.unbound.borrow_mut().insert(*id);
      function.clone()
    }
    Some(value) => value.clone(),
    // What the class's metaclass has, bound to the class.
    None => match self.metaclass_attribute(id, attr) {
      Some(found) => Self::bind_method(held, &found),
      None => Ty::External,
    },
    }
  }

  /// `super(C, cls)` with a class: what the first class after `C` in `cls`'s own order has, as
  /// reading it through the class gives it (data model 3.3.2.3): a plain function as it is
  /// (`__new__` among them, static without saying so), a class method bound to `cls`, a static
  /// method's function. Where none of the project's has it, a metaclass's `__new__` is
  /// `type.__new__`, which makes the class.
  fn held_after_in_class(&self, receiver: &Ty, after: &[usize], attr: &str) -> Option<Ty> {
    let Ty::Class { id: actual, .. } = receiver.undeclared().0 else {
      unreachable!()
    };
    let info = &self.classes[*actual];
    let found = after.iter().find_map(|class| self.classes[*class].attrs.get(attr));
    match found {
      Some(Ty::Descriptor(DescriptorKind::Class, function)) => Some(Ty::BoundMethod {
        receiver: Box::new(receiver.clone()),
        function: function.clone(),
      }),
      Some(Ty::Descriptor(DescriptorKind::Static, function)) => Some((**function).clone()),
      Some(found @ (Ty::Function { .. } | Ty::Descriptor(..))) => Some(found.clone()),
      // A value of any other kind, unless it may be a descriptor of its own.
      Some(found) => match self.class_of(found) {
        Some(of) if self.class_attribute(of, "__get__").is_some() => Some(Ty::External),
        _ => Some(found.clone()),
      },
      None if attr == "__new__" && info.metatype => {
        Some(self.type_new_value().unwrap_or(Ty::External))
      }
      None if info.outside || self.is_opaque(*actual) || is_dunder(attr) => Some(Ty::External),
      // Where a body is gone through as it is declared, the class may be one that inherits from
      // others besides.
      None if self.declared.now => Some(Ty::External),
      None => None,
    }
  }

  /// `super(C, self)` with an object: what the first class after `C` in the order of the object's
  /// class has, bound to the object (3.3.2.4).
  fn held_after_in_object(&self, receiver: &Ty, class: usize, attr: &str) -> Option<Ty> {
    let Some(actual) = &self.class_of(receiver) else {
      return Some(Ty::External);
    };
    // The classes after `class` in the order of the object the method was called on,
    // which is not necessarily `class`'s own order.
    let info = &self.classes[*actual];
    let after = info.mro.iter().skip_while(|c| **c != class).skip(1);
    let found = after
      .into_iter()
      .find_map(|class| self.classes[*class].attrs.get(attr));
    match found {
      Some(Ty::Descriptor(kind, function)) => {
        let class = Ty::Class {
          id: *actual,
          name: self.class_name(*actual).into(),
        };
        Some(Self::through_descriptor(*kind, function, Some(class)))
      }
      // A descriptor of the project's, which its `__get__` answers for (3.3.2.4).
      Some(found) if self.class_of(found).is_some_and(|of| self.class_attribute(of, "__get__").is_some()) => {
        Some(Ty::External)
      }
      Some(found) => Some(Self::bind_method(receiver, found)),
      // `object` supplies `__init__` and the like.
      None if self.is_opaque(*actual) || is_dunder(attr) => Some(Ty::External),
      // Where a body is gone through as it is declared, the object may be of a class that
      // inherits from others besides, which come after this one in its order.
      None if self.declared.now && self.after_in_a_subclass(class, *actual, attr) => Some(Ty::External),
      None => None,
    }
  }

  /// Whether `object` is one of a class of the project whose contents were forgotten, and neither
  /// what is left of them nor its class has `attr`.
  pub(super) fn only_forgotten(&self, object: &Ty, attr: &str) -> bool {
    let Ty::Ref(ObjectRef {
      kind: ObjectKind::Instance(class),
      ..
    }) = object.undeclared().0
    else {
      return false;
    };
    let forgotten = match self.load(object) {
      Ty::External => true,
      Ty::Instance { attrs, partial, .. } => partial && !attrs.contains_key(attr),
      _ => false,
    };
    forgotten && self.class_attribute(*class, attr).is_none()
  }

  pub(super) fn attribute_ty(&mut self, object: &Ty, attr: &str, span: TextRange) -> Ty {
    self.lookup_attribute(object, attr).unwrap_or_else(|| {
      self.relied.missing_for_now = self
        .class_of(object)
        .is_some_and(|class| self.set_in_a_method(class, attr));
      self.error(
        Rule::MissingAttribute,
        format!("`{}` has no attribute `{attr}`", self.show(object)),
        span,
      );
      self.relied.missing_for_now = false;
      Ty::Error
    })
  }

  /// Whether the body of `function` sets `attr` on its first parameter.
  pub(super) fn sets_on_first(&self, function: &FuncInfo<'m>, attr: &str) -> bool {
    let class = function.class.map_or("", |class| self.classes[class].name.as_str());
    let mut stores = function.def.on_first.stores.iter();
    stores.any(|stored| mangled(class, stored) == attr)
  }

  /// Notes that a method of the class of `object` is taken to be what the object has under its
  /// name, where the object may have something else there, which is found first (3.3.2): it was
  /// in the hands of code that is not followed, or given attributes under names not known. What
  /// is declared of an object is not proven anyway, and says so itself.
  pub(super) fn note_perhaps_hidden(&self, object: &Ty) {
    let declared = self.scope.heap.is_declared(object) && !self.scope.heap.kept_after_handed_on(object);
    if !declared && self.relied.on_unseen.get().is_none() {
      self.relied.on_unseen.set(Some(PERHAPS_HIDDEN_NOTE));
    }
  }

  /// Whether a method that may have run on an object of `class`, its own, inherited or of a class
  /// that inherits from it, sets `attr` on it. Only once every class is known.
  pub(super) fn hidden_by_own(&self, class: usize, attr: &str) -> bool {
    if self.declared.methods_of.is_none() || !self.declared.set_on_first.contains(attr) {
      return false;
    }
    let related = |owner: usize| self.classes[class].mro.contains(&owner) || self.classes[owner].mro.contains(&class);
    self
      .functions
      .iter()
      .any(|info| info.class.is_some_and(related) && self.sets_on_first(info, attr))
  }

  /// Whether some class that inherits from `actual` has `attr` in what comes after `class` in its
  /// order, or may have, where that is not all known.
  pub(super) fn after_in_a_subclass(&self, class: usize, actual: usize, attr: &str) -> bool {
    let subclasses = (0..self.classes.len()).filter(|sub| self.classes[*sub].mro.contains(&actual));
    subclasses.into_iter().any(|sub| {
      let mut after = self.classes[sub].mro.iter().skip_while(|other| **other != class).skip(1);
      self.is_opaque(sub) || after.any(|other| self.classes[*other].attrs.contains_key(attr))
    })
  }

  /// Whether a method of `class`, or of a class it inherits from, sets `attr` on its object.
  /// Whether a method of `class`, or of a class it inherits from, may set attributes on its
  /// object under names not written out (`self.__dict__.update(kwargs)`, `setattr(self, name,
  /// value)`): any attribute may be there.
  pub(super) fn sets_by_name_in_a_method(&self, class: usize) -> bool {
    let mro = &self.classes[class].mro;
    self
      .functions
      .iter()
      .any(|info| info.class.is_some_and(|owner| mro.contains(&owner)) && info.def.on_first.dynamic)
  }

  pub(super) fn set_in_a_method(&self, class: usize, attr: &str) -> bool {
    let mro = &self.classes[class].mro;
    self.functions.iter().any(|info| {
      info.class.is_some_and(|owner| mro.contains(&owner)) && self.sets_on_first(info, attr)
    })
  }
}
