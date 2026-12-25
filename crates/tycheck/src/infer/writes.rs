//! Setting an attribute (3.3.2): on an object, a class or a module, through what the class says of
//! it (`__setattr__`, a data descriptor), and assigning `__class__` or `__dict__` themselves.

use super::*;

impl<'m> TyCheck<'m> {
  /// `object.attr = value`
  pub(super) fn assign_attribute(&mut self, object: ExprId, attr: &str, value: Ty) {
    // Only for the write itself, not for a setter or descriptor that may take it instead.
    let plain_update = self.usage.plain_update.take();
    let object_ty = self.infer_expr(object);
    if self.raising.stopped.is_some() {
      return;
    }
    self.usage.plain_update = plain_update;
    self.assign_attribute_of(object, object_ty, attr, value);
  }

  /// Whether the class of `object`, whose attributes are assigned as Python's rules say, certainly holds a
  /// property without a setter under `attr`.
  fn lacks_setter(&self, object: &Ty, attr: &str) -> bool {
    let Some(class) = object.instance_class() else {
      return false;
    };
    !is_dunder(attr)
      && !self.is_taken_on_trust(object)
      && !self.classes[class].writes_hooked
      && self.reads_plainly(class)
      && matches!(
        self.class_attribute(class, attr),
        Some(Ty::Descriptor(
          DescriptorKind::Property(Accessor::Missing, _),
          _
        ))
      )
  }

  /// Reports assigning or deleting `object.attr`, a property without the `accessor` that would take it.
  pub(super) fn report_no_accessor(
    &mut self,
    object: ExprId,
    object_ty: &Ty,
    attr: &str,
    accessor: &str,
  ) {
    let class = object_ty
      .instance_class()
      .map(|class| self.class_name(class))
      .unwrap_or_default();
    let does = if accessor == "setter" {
      "setting"
    } else {
      "deleting"
    };
    self.report(
      Diagnostic::new(
        Rule::MissingAttribute,
        format!("property `{attr}` of `{class}` has no {accessor}"),
        self.module.span(object),
      )
      .with_note(format!("{does} it raises `AttributeError`")),
    );
  }

  /// [`TyCheck::assign_attribute`], once `object` has been worked out to be `object_ty`.
  pub(super) fn assign_attribute_of(&mut self, object: ExprId, object_ty: Ty, attr: &str, value: Ty) {
    let plain_update = self.usage.plain_update.take();
    self.note_stored_on(object, &object_ty);
    self.note_assigned_on(&object_ty, attr);
    // In a body checked on its own, a write through a name the function does not bind goes to
    // whatever the name holds when the function runs, which is what it is checked against
    // then (see `TyCheck::class_writes_of`).
    if self.scope.is_forgetting()
      && let Expr::Name(name) = &self.module.exprs[object]
    {
      let writing: Vec<usize> = self
        .fn_stack
        .iter()
        .filter_map(|ctx| ctx.func)
        .filter(|func| self.def(*func).free_names.contains(name))
        .collect();
      let write = (name.clone(), attr.to_string());
      for func in writing {
        if !self.functions[func].name_writes.contains(&write) {
          self.functions[func].name_writes.push(write.clone());
        }
      }
    }
    // An attribute the body sets on a parameter is not one the caller has to provide.
    if let Expr::Name(name) = &self.module.exprs[object]
      && self.scope.is_open_param(name)
    {
      self.scope.guard(name, Some(attr));
      self.note_mutated(name);
    }
    if let Ty::Module(module) = &object_ty {
      self.note_replaced(&module.clone(), attr);
    }
    // The attributes of a function that say what it takes and does.
    if matches!(attr, "__defaults__" | "__kwdefaults__" | "__code__") {
      let function = match &object_ty {
        Ty::BoundMethod { function, .. } => function,
        other => other,
      };
      if let Ty::Function { id, .. } = function {
        self.functions[*id].altered = true;
        self.remembering.world_epoch += 1;
        self.remembering.function_epoch += 1;
      }
    }
    // A `__setattr__` of the project's takes every assignment (3.3.2): called with the object,
    // the name and the value.
    if let Some(class) = object_ty.instance_class()
      && !self.scope.heap.is_declared(&object_ty)
      && let Some(hook) = self.project_hook(class, "__setattr__")
    {
      match hook {
        Some(hook) => {
          let args = vec![object_ty.clone(), Ty::Str(Some(attr.into())), value];
          self.call_write_hook(Some(object), &object_ty, hook, args);
        }
        // Code not followed takes the object and the value.
        None => {
          self.escape_expr(object, &object_ty);
          self.escape(&value);
        }
      }
      return;
    }
    // One of several, and code of the project's takes the write to one of them: each is written
    // to on a path of its own.
    if let Ty::Union(members) = &object_ty
      && members.iter().any(|member| self.takes_write(member, attr))
    {
      let returned = self.on_path_of_each(members.to_vec(), |this, member| {
        match this.takes_write(member, attr) {
          true => this.assign_attribute_of(object, member.clone(), attr, value.clone()),
          false => this.write_attribute(member, attr, &value, false),
        }
        Ty::None
      });
      self.stop_unless_returned(&returned);
      return;
    }
    // A data descriptor of the project's that the class holds under the name: its `__set__`.
    if self.follow_write_hook(&object_ty, attr, &value) {
      return;
    }
    // A property with a setter of the project's: the setter, called with the object and the
    // value.
    if self.follow_property_setter(&object_ty, attr, &value) {
      return;
    }
    // `obj.__dict__ = d` (data model, `object.__dict__`): the dict `d` itself becomes the
    // object's namespace. One that nothing else refers to is as its entries set on the object,
    // emptied.
    if attr == "__dict__" {
      if self.replace_namespace(&object_ty, &value) {
        return;
      }
      self.note_given_unseen_names(&object_ty);
    }
    // `obj.__class__ = C` (data model, `object.__class__`): the object, keeping what it holds,
    // is one of `C`, where `C` lays its objects out as the object's class does.
    if attr == "__class__" && self.replace_class(&object_ty, &value) {
      return;
    }
    // The assignment runs code we do not follow, or makes the object share what it holds with
    // something not followed: forget the object, and the value it was given.
    if self.write_is_hooked(&object_ty, attr) {
      // A property without a setter takes the write too, and raises (3.3.2.2).
      if self.lacks_setter(&object_ty, attr) {
        self.report_no_accessor(object, &object_ty, attr, "setter");
        return;
      }
      self.escape_expr(object, &object_ty);
      self.escape(&value);
      return;
    }
    self.usage.plain_update = plain_update;
    self.write_attribute(&object_ty, attr, &value, true);
    self.usage.plain_update = None;
    // Whatever else may be the same object, the variable written through certainly is. If what
    // it refers to stands for several objects, the others only may have been written: the
    // variable gets an object of its own that has been.
    if let Expr::Name(name) = &self.module.exprs[object]
      && let Ty::Ref(target) = &object_ty
      && self.scope.heap.is_summary(*target)
      && let Ty::Instance {
        class,
        name: class_name,
        mut attrs,
        partial,
      } = self.scope.heap.contents(*target)
    {
      attrs.insert(attr.to_string(), value);
      let own = self.scope.heap.alloc_standing_for(*target, Ty::Instance {
        class,
        name: class_name,
        attrs,
        partial,
      });
      if let Some(held) = self.scope.lookup_mut(name) {
        *held = own;
      }
    }
  }

  /// Whether class `class` stores what is set on its objects in `__dict__`, and nothing it
  /// inherits does otherwise: no `__slots__`, `__setattr__`, `__getattribute__` or `__dict__` of
  /// its own, and no base outside the project that might have them.
  pub(super) fn stores_plainly(&self, class: usize) -> bool {
    !self.classes[class].writes_hooked
      && self.project_hook(class, "__setattr__").is_none()
      && self.has_plain_dict(class)
  }

  /// Whether the objects of class `class` keep their attributes in a `__dict__` the project's
  /// code can write into, with nothing in between: no `__slots__`, no `__getattribute__` to
  /// answer for `__dict__`, no `__dict__` of its own, and no base outside the project. A
  /// `__setattr__` does not matter: writing into `__dict__` goes past it (django's
  /// `LazyObject` keeps what it wraps so).
  pub(super) fn has_plain_dict(&self, class: usize) -> bool {
    let info = &self.classes[class];
    !info.outside
      && !info.reads_hooked
      && info.mro.iter().all(|base| {
        let base = &self.classes[*base];
        base.slots.is_empty() && !base.slots_unknown
      })
      && self.class_attribute(class, "__dict__").is_none()
  }

  /// `obj.__dict__[name] = value`, where `obj` is a variable holding one object of a class
  /// that stores attributes plainly ([`TyCheck::stores_plainly`]): the key, worked out, and
  /// whether it was a name known, so that the object now holds `value` under it, as Python
  /// puts it there, past anything the class holds under the name (django's
  /// `cached_property.__get__`). `None`, with nothing evaluated, where it is not that.
  pub(super) fn store_in_instance_dict(&mut self, owner: ExprId, index: ExprId, value: &Ty) -> Option<(Ty, bool)> {
    let Some(Ty::Ref(target)) = self.peek_name(owner) else {
      return None;
    };
    let ObjectKind::Instance(class) = target.kind else {
      return None;
    };
    if self.scope.heap.is_summary(target) || !self.has_plain_dict(class) {
      return None;
    }
    let key = self.infer_expr(index);
    let Ty::Str(Some(name)) = &key else {
      return Some((key, false));
    };
    let name = name.clone();
    self.infer_expr(owner);
    self.write_attribute(&Ty::Ref(target), &name, value, true);
    Some((key, true))
  }

  /// `obj.__class__ = value`, where `obj` is one object of a class of the project and `value` a
  /// class of the project laid out as it is: both store attributes plainly, with no `__slots__`,
  /// and inherit from nothing outside the project. Every reference to an object says its class,
  /// so only one that no other object, and no variable but those of the function running,
  /// refers to is changed. Whether it was that, and has been done.
  pub(super) fn replace_class(&mut self, object_ty: &Ty, value: &Ty) -> bool {
    let (
      Ty::Ref(
        target @ ObjectRef {
          kind: ObjectKind::Instance(class),
          ..
        },
      ),
      Ty::Class { id: new, name: new_name },
    ) = (object_ty, value)
    else {
      return false;
    };
    let laid_out_plainly = |class: usize| {
      !self.is_opaque(class)
        && self.classes[class].mro.iter().all(|base| {
          let info = &self.classes[*base];
          self.stores_plainly(*base)
            && info.slots.is_empty()
            && !info.slots_unknown
            && !info.outside
            && !info.holds_dict
            && info.wraps_function.is_none()
            && !info.metatype
            && !self.defined.library_class_of.contains_key(base)
        })
    };
    let heap = &self.scope.heap;
    if heap.is_summary(*target)
      || heap.is_declared(object_ty)
      || !laid_out_plainly(*class)
      || !laid_out_plainly(*new)
      || heap.refers_since(0, target.id)
      || self.scope.refers_to_elsewhere(target.id)
    {
      return false;
    }
    let Ty::Instance { attrs, partial, .. } = heap.contents(*target) else {
      return false;
    };
    let (id, new, new_name) = (target.id, *new, new_name.clone());
    self.scope.heap.store(
      *target,
      Ty::Instance {
        class: new,
        name: new_name,
        attrs,
        partial,
      },
    );
    self.scope.rekind_running(id, ObjectKind::Instance(new));
    true
  }

  /// `obj.__dict__ = value`, where `obj` is one object of a class of the project that stores
  /// attributes plainly and `value` a dict that nothing else refers to, its keys strings written
  /// out: the object holds what the dict does, and nothing else. Whether it was that, and has
  /// been done. Otherwise the object would share its namespace with whatever holds the dict.
  pub(super) fn replace_namespace(&mut self, object_ty: &Ty, value: &Ty) -> bool {
    let (
      Ty::Ref(
        target @ ObjectRef {
          kind: ObjectKind::Instance(class),
          ..
        },
      ),
      Ty::Ref(dict),
    ) = (object_ty, value)
    else {
      return false;
    };
    let heap = &self.scope.heap;
    if heap.is_summary(*target)
      || heap.is_summary(*dict)
      || heap.is_declared(object_ty)
      || heap.is_declared(value)
      || !self.stores_plainly(*class)
    {
      return false;
    }
    let Ty::Dict {
      entries: Some(entries),
      ..
    } = heap.contents(*dict)
    else {
      return false;
    };
    if heap.refers_since(0, dict.id) || self.scope.refers_to(dict.id) {
      return false;
    }
    let mut attrs = crate::hash::IndexMap::default();
    for (key, entry) in entries.iter() {
      let ty::Key::Str(name) = key else {
        return false;
      };
      let held = match entry.present {
        true => entry.value.clone(),
        false => Ty::union(vec![entry.value.clone(), Ty::Absent]),
      };
      attrs.insert(name.to_string(), held);
    }
    let Ty::Instance { class, name, .. } = heap.contents(*target) else {
      return false;
    };
    self.scope.heap.store(
      *target,
      Ty::Instance {
        class,
        name,
        attrs: attrs.into(),
        partial: false,
      },
    );
    true
  }

  /// `obj.__dict__ = src.__dict__.copy()` (or `dict(src.__dict__)`): `obj` now has what `src`
  /// has set on it, the same values under the same names. How an object is copied without
  /// running `__init__`, after `cls.__new__(cls)` (peewee's `clone`). Only for two variables
  /// that each hold one object, of classes of the project that store attributes plainly.
  /// Whether it was that, and has been done; otherwise nothing has been inferred.
  pub(super) fn copy_instance_dict(&mut self, object: ExprId, value: ExprId) -> bool {
    let exprs = &self.module.exprs;
    let copied = match &exprs[value] {
      Expr::Call {
        callee,
        args,
        keywords,
      } if keywords.is_empty() => match (&exprs[*callee], args.as_slice()) {
        (Expr::Attribute { object, attr }, []) if attr == "copy" => *object,
        (Expr::Name(name), [dict])
          if name == "dict"
            && self.scope.lookup(name).is_none()
            && !self.module.bound_names.contains(name) =>
        {
          *dict
        }
        _ => return false,
      },
      _ => return false,
    };
    let (
      Expr::Attribute {
        object: source,
        attr: dict,
      },
      Expr::Name(target_name),
    ) = (&exprs[copied], &exprs[object])
    else {
      return false;
    };
    let Expr::Name(source_name) = &exprs[*source] else {
      return false;
    };
    if dict != "__dict__" {
      return false;
    }
    let (Some(Ty::Ref(source)), Some(Ty::Ref(target))) = (
      self.scope.lookup(source_name).cloned(),
      self.scope.lookup(target_name).cloned(),
    ) else {
      return false;
    };
    let (ObjectKind::Instance(source_class), ObjectKind::Instance(target_class)) =
      (source.kind, target.kind)
    else {
      return false;
    };
    let plain = |class: usize| self.stores_plainly(class);
    if self.scope.heap.is_summary(target) || !plain(source_class) || !plain(target_class) {
      return false;
    }
    let (Ty::Instance { attrs, partial, .. }, Ty::Instance { class, name, .. }) = (
      self.scope.heap.contents(source),
      self.scope.heap.contents(target),
    ) else {
      return false;
    };
    self.scope.heap.store(
      target,
      Ty::Instance {
        class,
        name,
        attrs,
        partial,
      },
    );
    true
  }

  /// Whether `object` is an object whose class may have code take an assignment to
  /// `object.attr`: a `__setattr__`, or a `__set__` or a property's setter it holds there.
  pub(super) fn takes_write(&self, object: &Ty, attr: &str) -> bool {
    object.instance_class().is_some_and(|class| {
      (!self.scope.heap.is_declared(object) && self.project_hook(class, "__setattr__").is_some())
        || self.write_is_hooked(object, attr)
    })
  }

  /// Whether assigning `object.attr` may run code rather than store the value: the class
  /// intercepts attribute assignment, the attribute is `__class__` or `__dict__`, or the class
  /// has something under that name that may be a property or other descriptor. Any other
  /// `__dunder__` (`self.__name__ = name`, as peewee's `Table` does; its `__data__`) is stored
  /// like any other attribute.
  pub(super) fn write_is_hooked(&self, object: &Ty, attr: &str) -> bool {
    self.write_is_hooked_as(object, attr, false)
  }

  /// [`TyCheck::write_is_hooked`]; `past_setattr` as for [`TyCheck::follow_write_hook_as`]:
  /// the class's `__setattr__` and `__delattr__` take no part.
  pub(super) fn write_is_hooked_as(&self, object: &Ty, attr: &str, past_setattr: bool) -> bool {
    // What an object is, rather than something it holds. Any other `__dunder__` written on an
    // object is held like any other attribute: Python looks for special methods on the class.
    const CHANGES_OBJECT: &[&str] = &["__class__", "__dict__"];
    match object {
      Ty::Instance { class, .. }
      | Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) => {
        CHANGES_OBJECT.contains(&attr)
          || (self.classes[*class].writes_hooked && !past_setattr)
          || (self.class_attribute(*class, attr).is_some_and(Ty::says_nothing)
            && !self.plain_class_value(*class, attr))
          || self.held_on_each_path(*class, attr).iter().any(|held| match held {
            // A property takes the write (and raises without a setter); a `staticmethod` or
            // `classmethod` defines no `__set__`, so the value goes on the object.
            Ty::Descriptor(DescriptorKind::Property(..), _) => true,
            Ty::Descriptor(..) => false,
            // An object of a class that defines `__set__` or `__delete__` (a data descriptor)
            // takes the write; one whose class certainly defines neither leaves it to the
            // object, as any other value the class holds does.
            Ty::Ref(ObjectRef {
              kind: ObjectKind::Instance(held),
              ..
            }) => !self.certainly_not_data_descriptor(*held),
            _ => false,
          })
      }
      Ty::Union(members) => members
        .iter()
        .any(|member| self.write_is_hooked_as(member, attr, past_setattr)),
      _ => false,
    }
  }

  /// What a class has for `hook` (`__setattr__`, `__delattr__`), defined or inherited: what
  /// Python calls for each assignment or deletion of an attribute of its objects (3.3.2).
  /// `Some(Some(function))` for a function of the project's, `Some(None)` for one not followed
  /// (from outside the project, or given up on), `None` for `object`'s own.
  pub(super) fn project_hook(&self, class: usize, hook: &str) -> Option<Option<usize>> {
    match self.class_attribute(class, hook)? {
      Ty::Function { id, .. } => Some(Some(*id)),
      _ => Some(None),
    }
  }

  /// Calls `hook`, a `__setattr__` or `__delattr__` of the project, with `args`, for an
  /// assignment or deletion on `object_ty`: what it does is what happens. Where it is not
  /// followed, it may do anything to the object, which is forgotten.
  pub(super) fn call_write_hook(&mut self, object: Option<ExprId>, object_ty: &Ty, hook: usize, args: Vec<Ty>) {
    match self.call_value(hook, args) {
      Some(returned) => self.stop_unless_returned(&returned),
      None => {
        self.run_unseen(hook);
        match object {
          Some(object) => self.escape_expr(object, object_ty),
          None => self.escape(object_ty),
        }
      }
    }
  }

  /// `object.__setattr__(object, attr, value)`: assigns as the default does, past whatever
  /// `__setattr__` the class has: a data descriptor of the class takes it, or a property's
  /// setter; otherwise it goes in the object's `__dict__`.
  pub(super) fn default_assign(&mut self, object: Option<ExprId>, object_ty: &Ty, attr: &str, value: Ty) {
    if self.follow_write_hook_as(object_ty, attr, &value, true)
      || self.follow_property_setter_as(object_ty, attr, &value, true)
    {
      return;
    }
    if self.write_is_hooked_as(object_ty, attr, true) {
      match object {
        Some(object) => self.escape_expr(object, object_ty),
        None => self.escape(object_ty),
      }
      return;
    }
    self.write_attribute(object_ty, attr, &value, true);
  }

  /// Whether `object` is an instance that certainly holds `attr` itself.
  pub(super) fn holds_own(&self, object: &Ty, attr: &str) -> bool {
    matches!(
      self.load(object),
      Ty::Instance { attrs, .. } if attrs.get(attr).is_some_and(|held| held.without_absent().is_none())
    )
  }

  /// Whether `value` is an object of the project that is certainly not a data descriptor: see
  /// [`TyCheck::certainly_not_data_descriptor`].
  pub(super) fn certainly_not_data_descriptor_object(&self, value: &Ty) -> bool {
    matches!(value, Ty::Ref(object) if matches!(object.kind, ObjectKind::Instance(_)))
      && !self.scope.heap.is_declared(value)
      && self.class_of(value).is_some_and(|class| self.certainly_not_data_descriptor(class))
  }

  /// Whether an object of `class` is certainly not a data descriptor: the class, a plain one of
  /// the project's, defines neither `__set__` nor `__delete__`, itself or through its bases.
  pub(super) fn certainly_not_data_descriptor(&self, class: usize) -> bool {
    self.reads_plainly(class)
      && !self.is_opaque(class)
      && self.class_attribute(class, "__set__").is_none()
      && self.class_attribute(class, "__delete__").is_none()
  }

  /// Sets `attr` on the object(s) `object` stands for. When it is exactly one object (and
  /// `certain`: `object` is not one of several possibilities), that object gets the value.
  /// Anything else that may be the object written to holds the value or what it held before
  /// (3.1, 7.2): the objects that stand for any of its class, and every object of the class when
  /// it is not known which one is written. Which, is a guess, so it is lost (see [`Ty::lost`]):
  /// still what it was if it is that, and nothing is reported of it.
  pub(super) fn write_attribute(&mut self, object: &Ty, attr: &str, value: &Ty, certain: bool) {
    match object {
      // Set on a function, it goes in the function's `__dict__` (data model 3.2), unless it is
      // one of the attributes every function has, which are not kept there.
      Ty::Function { id, dict, .. } => {
        if matches!(attr, "__name__" | "__qualname__" | "func_name") {
          self.functions[*id].renamed = true;
        }
        if FUNCTION_SLOTS.contains(&attr) {
          return;
        }
        let Some(dict) = dict else {
          // Which run of its `def` made it is not known: whatever was set is not followed.
          self.functions[*id].attrs_lost = true;
          self.forget_held(value);
          return;
        };
        let dict = Ty::Ref(*dict);
        let before = self.scope.heap.contents_of(&dict);
        self.assign_item_into(&dict, Ty::Str(Some(attr.into())), value.clone());
        // One of several it may be: set there, or not.
        if !certain
          && let (Some(before), Ty::Ref(target)) = (before, &dict)
        {
          let after = self.scope.heap.contents(*target);
          self.scope.heap.store(*target, before.join(&after));
        }
      }
      Ty::Ref(target) if matches!(target.kind, ObjectKind::Instance(_)) => {
        let target = *target;
        let exact = certain && !self.scope.heap.is_summary(target);
        // It may be held, from here on, by something nothing is known about: what is done to it
        // through there will not be seen.
        let mut held_unseen = self.scope.heap.hides_values(target);
        if exact {
          match self.scope.heap.contents(target) {
            Ty::Instance {
              class,
              name,
              mut attrs,
              partial,
            } => {
              attrs.insert(attr.to_string(), value.clone());
              let contents = Ty::Instance {
                class,
                name,
                attrs,
                partial,
              };
              self.scope.heap.store(target, contents);
            }
            // Nothing is known about the object; it holds the value all the same.
            _ => {
              crate::heap::note_wrote_unknown(target.id);
              held_unseen = true;
            }
          }
        }
        for other in self.scope.heap.may_be(target) {
          if exact && other.id == target.id {
            continue;
          }
          let Ty::Instance {
            class,
            name,
            mut attrs,
            partial,
          } = self.scope.heap.contents(other)
          else {
            held_unseen |= !exact;
            continue;
          };
          // Not a union of old and new alone: a guessed possibility must not be reported on as
          // if a path led to it.
          let before = attrs.get(attr).cloned();
          if before.as_ref() == Some(value) {
            continue;
          }
          let before = before.unwrap_or_else(|| Ty::unlisted(partial));
          let lost = Ty::union([before.clone(), value.clone(), Ty::External]);
          if lost == before {
            continue;
          }
          attrs.insert(attr.to_string(), lost);
          let contents = Ty::Instance {
            class,
            name,
            attrs,
            partial,
          };
          self.scope.heap.store(other, contents);
        }
        if held_unseen {
          self.forget_held(value);
        }
      }
      Ty::Module(module) => match self.index.module(module) {
        Some(id) => {
          let value = match (certain, self.scope.module_variable(id, attr)) {
            (true, _) => value.clone(),
            // One of several it may be: given the value, or as it was.
            (false, before) => Ty::union([before.cloned().unwrap_or(Ty::External), value.clone()]),
          };
          self.scope.set_module_variable(id, attr, value);
        }
        // A module of the standard library, not followed.
        None => self.forget_held(value),
      },
      // Stored somewhere we do not follow: what is done to it through there will not be seen.
      Ty::External | Ty::Error => self.forget_held(value),
      Ty::Class { id, .. } => {
        let id = *id;
        self.patch_class(id);
        if !plain_value(value)
          && self.usage.plain_update.as_deref() != Some(attr)
          && !self.classes[id].impure_writes.iter().any(|name| name == attr)
        {
          self.classes[id].impure_writes.push(attr.to_string());
        }
        // Written now, on this path (at module level, or in a call being followed): the class
        // holds the value on this path, as an object would.
        if !self.scope.is_forgetting()
          && !changes_class(attr)
          && !self.classes[id].volatile.iter().any(|name| name == attr)
        {
          let before = self.own_class_attribute(id, attr);
          let value = match certain {
            true => value.clone(),
            // One of several it may be: given the value, or as it was (`Absent` for nothing).
            false => Ty::union([value.clone(), before.clone().unwrap_or(Ty::Absent)]),
          };
          self.scope.note_class_attr_before(id, attr, before);
          self.scope.set_class_attr(id, attr, value);
          return;
        }
        // In a function definition, whose body runs only where the function is called (8.7):
        // what it was given is not known, and the class holds it only from then on. What it
        // holds where the function is called is the call's to set, or its summary's to give up;
        // a body checked on its own, running at a time not known, does not know what it finds.
        self.forget_held(value);
        for ctx in &self.fn_stack {
          if let Some(func) = ctx.func {
            let write = (id, attr.to_string());
            if !self.functions[func].class_writes.contains(&write) {
              self.functions[func].class_writes.push(write);
            }
          }
        }
        if changes_class(attr) {
          // `__bases__`, `__class__` and the like change what the class is.
          self.classes[id].replaced = true;
          self.classes[id].changed_in_project = true;
          crate::heap::giving_up_for("its `__bases__`, `__class__` or the like assigned", || {
            self.note_class_given_up(id)
          });
        }
        if self.scope.is_forgetting() && !changes_class(attr) {
          let info = &mut self.classes[id];
          if !info.written_in_bodies.iter().any(|name| name == attr) {
            info.written_in_bodies.push(attr.to_string());
          }
          return;
        }
        if self.classes[id].attrs.get(attr) != Some(value) {
          self.class_attr_unknown(id, attr);
        }
      }
      // Any of several objects: each only may be the one written, unless they are
      // alternatives, only one of which exists on any path.
      Ty::Union(members) => {
        let exact = certain && self.scope.heap.alternatives_of(members).is_some();
        for member in members {
          self.write_attribute(member, attr, value, exact);
        }
      }
      // An object of a class of the standard library, whose attributes are not kept.
      _ => self.forget_held(value),
    }
  }

  /// `object.attr = value`, where the object's class holds a data descriptor of the project's
  /// under `attr` and writes attributes as Python's rules say: the descriptor's `__set__` is
  /// called with the object and the value, and followed. Whether it was; if not, the write is
  /// handled as it was before.
  pub(super) fn follow_write_hook(&mut self, object_ty: &Ty, attr: &str, value: &Ty) -> bool {
    self.follow_write_hook_as(object_ty, attr, value, false)
  }

  /// [`TyCheck::follow_write_hook`]; `past_setattr` for `object.__setattr__`, which assigns as
  /// the default does whatever `__setattr__` the class has.
  pub(super) fn follow_write_hook_as(&mut self, object_ty: &Ty, attr: &str, value: &Ty, past_setattr: bool) -> bool {
    let Some(class) = object_ty.instance_class() else {
      return false;
    };
    if is_dunder(attr) || (self.classes[class].writes_hooked && !past_setattr) || !self.reads_plainly(class) {
      return false;
    }
    let found = self.held_on_each_path(class, attr);
    let setter = |this: &Self, found: &Ty| -> Option<(Ty, usize)> {
      let Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(kind),
        ..
      }) = found
      else {
        return None;
      };
      if !this.reads_plainly(*kind) || this.classes[*kind].writes_hooked {
        return None;
      }
      match this.class_attribute(*kind, "__set__") {
        Some(Ty::Function { id, .. }) => Some((found.clone(), *id)),
        _ => None,
      }
    };
    if !found.iter().any(|found| setter(self, found).is_some()) {
      return false;
    }
    let one = found.len() == 1;
    let mut followed = true;
    let returned = self.on_path_of_each(found, |this, found| {
      let Some((descriptor, set)) = setter(this, found) else {
        // Nothing the class holds takes it on this path: it goes on the object, unless what
        // the class holds is not known.
        match found {
          Ty::External | Ty::Descriptor(DescriptorKind::Property(..), _) => {
            this.escape(object_ty);
            this.escape(value);
          }
          _ => this.write_attribute(object_ty, attr, value, true),
        }
        return Ty::None;
      };
      let args = vec![descriptor.clone(), object_ty.clone(), value.clone()];
      if let Some(returned) = this.call_value(set, args) {
        return returned;
      }
      this.run_unseen(set);
      this.escape(&descriptor);
      if one {
        followed = false;
      } else {
        this.escape(object_ty);
        this.escape(value);
      }
      Ty::None
    });
    self.stop_unless_returned(&returned);
    followed
  }
}
