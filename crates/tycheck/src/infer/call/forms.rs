//! Calls told by how they are written, before what is called is worked out: `C.mro()`,
//! `type.__new__(...)`, `f.cache_clear()` and others that say more than reading the callee would.

use super::*;

impl<'m> TyCheck<'m> {
  /// `collections.OrderedDict(...)`, and `mro()` of a builtin class.
  pub(super) fn call_of_library_class(&mut self, written: Written<'m>, plain: bool) -> Option<Ty> {
    let Written { call, callee, args, keywords } = written;
    let module = self.module;
    // `collections.OrderedDict(...)` takes what `dict(...)` takes, and makes a dict of its own
    // class (Library Reference, `collections`).
    if plain
      && args.len() <= 1
      && let Some(Ty::Stub(stub)) = self.peek_value(callee)
      && &*stub.name == "collections.OrderedDict"
    {
      self.infer_expr(callee);
      if let Some(made) = self.builtin_call(call, "dict", args, keywords) {
        if let Ty::Ref(object) = &made {
          let kind = super::super::DictKind {
            class: Some("collections.OrderedDict"),
            factory: None,
          };
          self.dict_kinds.insert(object.id, kind);
        }
        return Some(made);
      }
    }

    // `C.mro()`, `C` a builtin class: its method resolution order, as Python has it (typeshed's
    // stubs give some of them bases they do not have, as `Sequence` for `str`).
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "mro"
      && args.is_empty()
      && keywords.is_empty()
      && plain
      && let Some(Ty::Stub(stub)) = self.peek_value(*object)
      && let Some(order) = builtin_mro(&stub.name)
    {
      self.infer_expr(*object);
      let classes: Vec<Ty> = order
        .iter()
        .filter_map(|name| self.stdlib.class_named("builtins", name))
        .map(|class| self.stdlib.value(class))
        .collect();
      if classes.len() == order.len() {
        return Some(self.alloc(Ty::list_of(classes)));
      }
    }
    None
  }

  /// Calls that make a class, and `mro()` of one of the project.
  pub(super) fn call_making_class(&mut self, written: Written<'m>, plain: bool) -> Option<Ty> {
    let Written { call, callee, args, keywords } = written;
    let module = self.module;
    // `meta(name, bases, namespace)` while a metaclass makes a class from `namespace`: the
    // class, made by `meta` instead (`six.with_metaclass`).
    if keywords.is_empty()
      && plain
      && !self.making_class.is_empty()
      && let Some(made) = self.remake_class(call, callee, args)
    {
      return Some(made);
    }
    // `cls.mro()`, and `type.mro(cls)`: a new list of the classes in the order `cls.__mro__`
    // holds, which reading it changes nothing of (`type.mro`).
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "mro"
      && keywords.is_empty()
      && plain
      && let Some(class) = match args {
        [] => Some(*object),
        [class] if matches!(&module.exprs[*object], Expr::Name(name) if name == "type")
          && self.names_builtin(*object, "type") => Some(*class),
        _ => None,
      }
      && let Some(Ty::Class { id, .. }) = self.peek_held(class)
      && (!args.is_empty() || self.class_attribute(id, "mro").is_none())
      && let Some(order) = self.class_order(id)
    {
      self.infer_expr(*object);
      for arg in args {
        self.infer_expr(*arg);
      }
      return Some(self.alloc(Ty::list_of(order)));
    }
    // `type.__new__(cls, name, bases, namespace)` while a metaclass that is followed makes
    // a class.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "__new__"
      && !self.making_class.is_empty()
      && let Some(made) = self.type_new(Some(*object), args)
    {
      return Some(made);
    }
    // `type.__new__` kept in a variable first (`super_new = super(M, cls).__new__`), called.
    if let Expr::Name(_) = &module.exprs[callee]
      && keywords.is_empty()
      && plain
      && let Some(Ty::Stub(stub)) = self.peek_name(callee)
      && &*stub.name == "builtins.type.__new__"
      && let Some(made) = match self.making_class.is_empty() {
        true => self.type_new_outside(None, args),
        false => self.type_new(None, args),
      }
    {
      self.infer_expr(callee);
      return Some(made);
    }
    // `type.__new__(M, name, bases, namespace)` anywhere else: the class `type` makes, of
    // metaclass `M` (`six.with_metaclass`).
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "__new__"
      && self.making_class.is_empty()
      && let Some(made) = self.type_new_outside(Some(*object), args)
    {
      return Some(made);
    }
    None
  }

  /// Methods known by the name they are called under, whatever reading that name would give.
  pub(super) fn call_of_known_method(&mut self, written: Written<'m>, plain: bool) -> Option<Ty> {
    let Written { callee, args, keywords, .. } = written;
    let module = self.module;
    // `f.cache_clear()`, `f.cache_info()` and `f.cache_parameters()` on a function `lru_cache`
    // wraps (Library Reference, `functools.lru_cache`): they touch only the cache, and call
    // nothing. What the cache answered before is kept as what a call may give: clearing it on
    // one path is not clearing it on all.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && matches!(attr.as_str(), "cache_clear" | "cache_info" | "cache_parameters")
      && args.is_empty()
      && keywords.is_empty()
      && plain
      && let Some(given) = self.cache_method(*object, attr)
    {
      return Some(given);
    }
    // `super(C, self).__get__(instance, owner)`, `self` an object built on `classmethod` or
    // `staticmethod` and no class after `C` in its order defining `__get__`: the builtin's.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "__get__"
      && keywords.is_empty()
      && plain
      && matches!(args, [_] | [_, _])
      && matches!(&module.exprs[*object], Expr::Call { callee, .. } if self.names_builtin(*callee, "super"))
      && let Some(got) = self.super_builtin_get(*object, args)
    {
      return Some(got);
    }
    // `cls.__new__(cls)`: an object of `cls` with nothing set on it, if `object.__new__` is
    // what is called.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "__new__"
      && let [made] = args
      && keywords.is_empty()
      && plain
      && let Some(instance) = self.object_new(*object, *made)
    {
      return Some(instance);
    }
    None
  }
}
