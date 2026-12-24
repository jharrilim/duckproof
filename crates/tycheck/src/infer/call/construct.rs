//! Making an object of a class by calling it (3.3.3.7): its `__new__`, then its `__init__`.

use super::*;

impl<'m> TyCheck<'m> {
  /// Whether `__init__` after `class`, for an object `receiver`, is that of a base from outside
  /// the project that does nothing to how its subclasses' objects are read: no class of the
  /// project after `class` defines one, and its only bases from outside are such.
  pub(super) fn reaches_plain_base(&self, class: ClassId, receiver: &Ty) -> bool {
    let Some(actual) = self.class_of(receiver) else {
      return false;
    };
    let info = &self.classes[actual];
    info.plainly_outside
      && info.mro.contains(&class)
      && info
        .mro
        .iter()
        .skip_while(|member| **member != class)
        .skip(1)
        .all(|member| !self.classes[*member].attrs.contains_key("__init__"))
  }

  /// Whether `super(class, receiver).attr` is what `object` has: every class the receiver's
  /// is made of is the project's and unchanged, and none after `class` defines `attr`.
  pub(super) fn reaches_object(&self, class: ClassId, receiver: &Ty, attr: &str) -> bool {
    let Some(actual) = self.class_of(receiver) else {
      return false;
    };
    let mro = &self.classes[actual].mro;
    let unchanged = mro.iter().all(|member| {
      let info = &self.classes[*member];
      !info.outside && !info.replaced && !info.handed_on && !info.opaque
    });
    unchanged
      && mro.contains(&class)
      && mro
        .iter()
        .skip_while(|member| **member != class)
        .skip(1)
        .all(|member| !self.classes[*member].attrs.contains_key(attr))
  }

  /// Objects of each of `classes`, which `init` makes, as alternatives: `init` runs once, for
  /// whichever of them is made.
  pub(super) fn instantiate_together(
    &mut self,
    classes: &[(ClassId, String)],
    init: &Ty,
    call: &CallArgs<'_>,
  ) -> Ty {
    let Ty::Function { id, params, .. } = init else {
      return Ty::External;
    };
    let id = *id;
    let instances: Vec<Ty> = classes
      .iter()
      .map(|(class, name)| {
        self.alloc(Ty::Instance {
          class: *class,
          name: name.clone().into(),
          attrs: IndexMap::default().into(),
          partial: false,
        })
      })
      .collect();
    let group = instances
      .iter()
      .filter_map(Ty::object_ref)
      .map(|object| object.id)
      .collect::<Vec<_>>();
    self.scope.heap.make_alternatives(&group);
    let made = Ty::union(instances);
    let name = classes
      .iter()
      .map(|(_, name)| name.as_str())
      .collect::<Vec<_>>()
      .join(" | ");
    let self_param = self.def(id).params.first().map(|p| p.name.clone());
    match (
      self.call_function(&name, id, params, Some(made.clone()), call),
      self_param,
    ) {
      (Ok((_, mut frame)), Some(self_param)) => match frame.vars.swap_remove(self_param.as_str()) {
        Some(after) if after == made => after,
        _ => Ty::External,
      },
      (Err(skipped), _) => {
        if skipped.unfollowed() {
          self.unevaluated(id, skipped);
          self.escape_args(call);
        }
        // What it returns is the object made, which is not known.
        self.last_call.summarized = None;
        Ty::External
      }
      (Ok(_), None) => Ty::External,
    }
  }

  /// `owner.__new__(made)` that is `object.__new__` (data model 3.3.1): `owner` is `object`
  /// itself, a class of the project that `made` is built from and none of whose order has a
  /// `__new__`, or `super(...)` whose classes after the one named have none. It makes an
  /// object of `made`, a class of the project with no metaclass, without running anything
  /// else, whatever `__new__` `made` has itself. How an object is copied (peewee's `clone`),
  /// with its `__dict__` then filled in, and what a `__new__` of the project starts from.
  pub(super) fn object_new(&mut self, owner: ExprId, made: ExprId) -> Option<Ty> {
    let is_object = self.names_builtin(owner, "object");
    let owner_ty = self.infer_expr(owner);
    let Ty::Class { id: class, name } = self.infer_expr(made) else {
      return None;
    };
    let info = &self.classes[class];
    let from_object = match &owner_ty {
      _ if is_object => true,
      Ty::Class { id: owner, .. } => {
        info.mro.contains(owner) && self.class_attribute(*owner, "__new__").is_none()
      }
      Ty::Super { class: named, receiver } if matches!(&**receiver, Ty::Class { id, .. } if *id == class) => {
        self.super_class_order(*named, receiver).is_some_and(|after| {
          after
            .iter()
            .all(|member| !self.classes[*member].attrs.contains_key("__new__"))
        })
      }
      _ => false,
    };
    let plain = from_object
      && !info.holds_dict
      && info.mro.iter().all(|member| {
        let member = &self.classes[*member];
        !member.outside
          && member.metaclass.is_none()
          && !member.made_by_metaclass
          && !member.reads_hooked
          && !member.replaced
      });
    plain.then(|| {
      self.alloc(Ty::Instance {
        class,
        name,
        attrs: IndexMap::default().into(),
        partial: false,
      })
    })
  }

  /// Gives `instance`, a new object of a class that inherits from `dict`, the dict it holds
  /// (see [`crate::infer::ClassInfo::holds_dict`]). With no `__init__` of the project's, it is
  /// `dict`'s, which fills it as `dict(...)` would from what the call passes: nothing, or one
  /// dict, and keywords. Otherwise, or passed anything else, what it holds is not known: an
  /// `__init__` of the project's may fill it through `dict.__init__`, which is not followed.
  pub(super) fn give_held_dict(&mut self, instance: &Ty, dicts_init: bool, call: &CallArgs<'_>) {
    let Ty::Ref(object) = instance else {
      return;
    };
    let unknown = || Ty::dict(Ty::External, Ty::External);
    let mut held = if !dicts_init || !call.handed.is_empty() {
      unknown()
    } else {
      match call.arg_tys.as_slice() {
        [] => Ty::dict_of(ty::Entries::default()),
        [given] => match self.load(given) {
          dict @ Ty::Dict { .. } => dict,
          _ => unknown(),
        },
        _ => unknown(),
      }
    };
    for ((name, _), value) in call.keywords.iter().zip(&call.keyword_tys) {
      let key = Ty::Str(Some(name.clone().into()));
      held = match held {
        Ty::Dict {
          key: keys,
          value: values,
          entries,
          known,
        } => {
          let (entries, known) =
            super::super::collections::put_in(entries.as_deref(), known.as_deref(), &key, value, &|key: &Ty| {
              self.dict_key(key)
            });
          match entries {
            Some(entries) => Ty::dict_of(entries.into_inner()),
            None => Ty::Dict {
              key: Box::new(Ty::union([*keys, key])),
              value: Box::new(Ty::union([*values, value.clone()])),
              entries: None,
              known,
            },
          }
        }
        other => other,
      };
    }
    if held.entries().is_none() {
      // Whatever it was handed may be in it, held where it is not followed.
      for value in call.arg_tys.iter().chain(&call.keyword_tys) {
        self.escape(value);
      }
    }
    let held = self.alloc(held);
    if let Ty::Instance {
      class,
      name,
      mut attrs,
      partial,
    } = self.scope.heap.contents(*object)
    {
      attrs.insert(crate::infer::HELD_DICT.to_string(), held);
      self.scope.heap.store(
        *object,
        Ty::Instance {
          class,
          name,
          attrs,
          partial,
        },
      );
    }
  }

  /// The `__new__` calling class `class` runs, where it is a function of the project that is
  /// followed: the class and every class it is built from are the project's, with no
  /// metaclass, nothing answering reads itself, and no dict held.
  pub(in crate::infer) fn followed_new(&self, class: ClassId) -> Option<Ty> {
    let info = &self.classes[class];
    let plain = !info.holds_dict
      && info.mro.iter().all(|member| {
        let member = &self.classes[*member];
        !member.outside
          && member.metaclass.is_none()
          && !member.made_by_metaclass
          && !member.reads_hooked
          && !member.replaced
      });
    if !plain {
      return None;
    }
    match self.class_attribute(class, "__new__")? {
      function @ Ty::Function { .. } => Some(function.clone()),
      Ty::Descriptor(DescriptorKind::Static, function) => match &**function {
        function @ Ty::Function { .. } => Some(function.clone()),
        _ => None,
      },
      _ => None,
    }
  }

  /// `Class(args)` where the class's own `__new__` is followed (data model 3.3.1): it is
  /// called with the class first, and what it gives, if an object of the class, then has its
  /// `__init__` run with the same arguments; anything else is given as it is.
  pub(super) fn instantiate_through_new(
    &mut self,
    class: ClassId,
    name: &str,
    new: Ty,
    call: &CallArgs<'_>,
  ) -> Ty {
    let Ty::Function {
      id: new, params, ..
    } = new
    else {
      return Ty::External;
    };
    let cls = Ty::Class {
      id: class,
      name: name.into(),
    };
    let made = match self.call_function(name, new, &params, Some(cls), call) {
      Ok((made, _)) => made,
      Err(skipped) => {
        if skipped.unfollowed() {
          self.unevaluated(new, skipped);
        }
        self.last_call.summarized = None;
        self.escape_args(call);
        if let Some(Ty::Function { id, .. }) = self.class_attribute(class, "__init__") {
          let id = *id;
          self.run_unseen(id);
        }
        return Ty::External;
      }
    };
    match self.load(&made) {
      Ty::Instance {
        class: made_class,
        name: made_name,
        ..
      } if self.classes[made_class].mro.contains(&class) => {
        self.init_object(made_class, made_name.to_string(), made, call)
      }
      // An object of a class of the project not built from this one, or a builtin value:
      // `__init__` does not run.
      Ty::Instance { class: other, .. } if !self.classes[other].outside => made,
      Ty::None
      | Ty::Bool(_)
      | Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. } => made,
      _ => {
        self.escape_args(call);
        if let Some(Ty::Function { id, .. }) = self.class_attribute(class, "__init__") {
          let id = *id;
          self.run_unseen(id);
        }
        Ty::External
      }
    }
  }

  /// `Class(args)`: runs `__init__` on a fresh instance to learn its attributes.
  pub(super) fn instantiate(&mut self, class: ClassId, name: String, call: &CallArgs<'_>) -> Ty {
    if let Some(new) = self.followed_new(class) {
      return self.instantiate_through_new(class, &name, new, call);
    }
    let instance = self.alloc(Ty::Instance {
      class,
      name: name.clone().into(),
      attrs: IndexMap::default().into(),
      partial: false,
    });
    let init = self.class_attribute(class, "__init__").cloned();
    if self.classes[class].holds_dict {
      self.give_held_dict(&instance, init.is_none(), call);
    }
    // `__new__`, a metaclass, or an `__init__` that is not a plain function: what calling the
    // class gives is not known, and whatever runs gets the arguments.
    if self.classes[class].construction_unknown || init.as_ref().is_some_and(Ty::says_nothing) {
      self.escape_args(call);
      // Its own `__new__` and `__init__` run all the same, as far as they are the project's.
      for hook in ["__new__", "__init__"] {
        if let Some(Ty::Function { id, .. }) = self.class_attribute(class, hook) {
          let id = *id;
          self.run_unseen(id);
        }
      }
      return Ty::External;
    }
    self.init_object(class, name, instance, call)
  }

  /// Runs the `__init__` of `class` on `instance`, an object of it just made, with the
  /// arguments of `call`: the object as `__init__` leaves it.
  pub(super) fn init_object(&mut self, class: ClassId, name: String, instance: Ty, call: &CallArgs<'_>) -> Ty {
    let init = self.class_attribute(class, "__init__").cloned();
    if init.as_ref().is_some_and(Ty::says_nothing) {
      self.escape_args(call);
      // Its own `__new__` and `__init__` run all the same, as far as they are the project's.
      for hook in ["__new__", "__init__"] {
        if let Some(Ty::Function { id, .. }) = self.class_attribute(class, hook) {
          let id = *id;
          self.run_unseen(id);
        }
      }
      return Ty::External;
    }
    let Some(Ty::Function { id, params, .. }) = init else {
      // An `__init__` of a library's runs unseen, and may raise anything.
      if init.is_some() || self.is_opaque(class) {
        self.may_raise_anything();
      }
      // `classmethod(f)` or `staticmethod(f)`, built on: the object holds `f`.
      if self.classes[class].wraps_function.is_some()
        && init.is_none()
        && let [function] = call.arg_tys.as_slice()
        && call.keywords.is_empty()
        && call.handed.is_empty()
        && let Ty::Ref(object) = &instance
        && let Ty::Instance {
          class,
          name,
          mut attrs,
          partial,
        } = self.scope.heap.contents(*object)
      {
        attrs.insert(crate::infer::HELD_FUNCTION.to_string(), function.clone());
        self.scope.heap.store(
          *object,
          Ty::Instance {
            class,
            name,
            attrs,
            partial,
          },
        );
        return instance;
      }
      let has_args = !call.is_empty();
      // An inherited `__init__` we cannot see may take anything. `object.__init__` takes
      // the arguments `__new__` was given where the class has a `__new__` of its own.
      if init.is_none()
        && has_args
        && !self.is_opaque(class)
        && self.class_attribute(class, "__new__").is_none()
      {
        self.error(
          Rule::Arity,
          format!("`{name}` takes no arguments"),
          self.module.span(call.call),
        );
      }
      return instance;
    };

    let self_param = self.def(id).params.first().map(|p| p.name.clone());
    let result = self.call_function(&name, id, &params, Some(instance.clone()), call);
    match (result, self_param) {
      // It raised: there is no object.
      (Ok((Ty::Never, _)), _) => Ty::Never,
      (Ok((_, mut frame)), Some(self_param)) => match frame.vars.swap_remove(self_param.as_str()) {
        // The object as `__init__` left it.
        Some(after) if after == instance => after,
        // `__init__` rebound its first parameter, or the object escaped: not known.
        _ => Ty::External,
      },
      // `__init__` was not followed (too deep, too much work, no `self` to follow it by), so
      // what it set on the object is not known.
      (Err(skipped), _) => {
        if skipped.unfollowed() {
          self.unevaluated(id, skipped);
          self.escape_args(call);
        }
        // What it returns is the object made, which is not known.
        self.last_call.summarized = None;
        if matches!(skipped, Skipped::Rejected | Skipped::Unwinding)
          || self.classes[class].construction_unknown
        {
          return Ty::External;
        }
        // A constructor that is only declared makes what the class is declared to be.
        if skipped == Skipped::Declared {
          let made = Ty::Instance {
            class,
            name: name.clone().into(),
            attrs: IndexMap::default().into(),
            partial: true,
          };
          return self.declared_value(&made);
        }
        // Whatever `__init__` does, calling the class gives the object it was handed (3.3.1),
        // which it may have kept elsewhere too; what that holds is not known.
        self.escape(&instance);
        instance
      }
      (Ok(_), None) => Ty::External,
    }
  }
}
