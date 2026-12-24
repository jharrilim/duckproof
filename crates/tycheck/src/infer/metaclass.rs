//! Classes a metaclass of the project makes: the class statement calls the metaclass, and
//! what its `__new__` and `__init__` do to the class is followed as any call is.
//!
//! Only a metaclass whose bases outside the project are `type` alone is followed: what
//! `type.__new__` does is known, and nothing else from outside runs. Calling the class then
//! runs `type.__call__`, unless the metaclass defines its own.

use diagnostics::TextRange;
use hir::{Expr, ExprId};
use crate::hash::IndexMap;

use super::call::Followed;
use super::{DescriptorKind, TyCheck};
use crate::scope::Cause;
use crate::ty::{Accessor, Entry, Ty};

/// What calling a class's metaclass came to, as the class statement calls it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Made {
  /// Followed, and it gave the class.
  Made,
  /// Followed, and it raises on every path: so does the class statement (3.3.3, 8.8), which
  /// binds nothing.
  Raised,
  /// Followed, or run without being followed, and it gave something else: see
  /// [`TyCheck::unmade_class`].
  Unmade,
  /// Not called here: there is no metaclass of the project that makes the class, or the
  /// bases' metaclasses do not agree on one.
  NotCalled,
}

/// A class being made by a metaclass that is followed: the class, and the namespace it was
/// given with what that held when the metaclass was called.
pub(super) struct Making {
  pub(super) class: usize,
  namespace: Ty,
  held: Ty,
}

impl<'m> TyCheck<'m> {
  /// Calls the metaclass of class `id`, named `class_name`, the way the class statement does:
  /// `__new__` with the name, the bases and the namespace, and then `__init__` if `init`. The
  /// namespace is `given`, or else what the class's body gave it. What is found to fail is
  /// reported `at`. Whether it was followed and gave the class, or raised (see
  /// [`Self::unmade_class`] for when it was neither). `written` is every base the statement lists, as values, where some are
  /// not the project's (`unittest.TestCase`); `bases` are those of the project.
  pub(super) fn make_class(
    &mut self,
    id: usize,
    class_name: &str,
    at: TextRange,
    bases: &[usize],
    written: Option<Vec<Ty>>,
    given: Option<Ty>,
    init: bool,
  ) -> Made {
    let Some(metaclass) = self.classes[id].metaclass else {
      return Made::NotCalled;
    };
    // Any metaclass a base has is this one or one it derives from: this is what makes it.
    let follows = self.classes[metaclass].metatype
      && bases.iter().all(|base| {
        self.classes[*base]
          .metaclass
          .is_none_or(|other| self.classes[metaclass].mro.contains(&other))
      });
    if !follows {
      return Made::NotCalled;
    }
    let metaclass_ty = Ty::Class {
      id: metaclass,
      name: self.class_name(metaclass).into(),
    };
    let made = Ty::Class {
      id,
      name: class_name.into(),
    };
    let name = Ty::Str(Some(class_name.into()));
    let bases_ty = Ty::Tuple(written.unwrap_or_else(|| {
      bases
        .iter()
        .map(|base| Ty::Class {
          id: *base,
          name: self.class_name(*base).into(),
        })
        .collect()
    }));
    let namespace = match given {
      Some(given) => given,
      None => self.class_namespace(id),
    };
    let held = self.load(&namespace);

    // `type.__new__` makes the class, unless the metaclass has a `__new__` of its own.
    let new = self.class_attribute(metaclass, "__new__").cloned();
    let given = match new {
      None => Some(made.clone()),
      Some(Ty::Function { id: new, .. }) => {
        self.making_class.push(Making {
          class: id,
          namespace: namespace.clone(),
          held,
        });
        let args = vec![
          metaclass_ty.clone(),
          name.clone(),
          bases_ty.clone(),
          namespace.clone(),
        ];
        let given = self.metaclass_call(new, args, at);
        self.making_class.pop();
        given
      }
      Some(_) => None,
    };
    match given {
      Some(Ty::Never) => return Made::Raised,
      Some(given) if given == made => {}
      _ => return Made::Unmade,
    }
    let init_method = self.class_attribute(metaclass, "__init__").cloned();
    if init && let Some(Ty::Function { id: init, .. }) = init_method {
      let args = vec![made.clone(), name, bases_ty, namespace];
      match self.metaclass_call(init, args, at) {
        None => return Made::Unmade,
        Some(Ty::Never) => return Made::Raised,
        Some(_) => {}
      }
    }
    Made::Made
  }

  /// The namespace the class statement of class `id` hands its metaclass: what its body gave,
  /// and what Python puts there besides (`__module__`, `__qualname__`, `__doc__`).
  fn class_namespace(&mut self, id: usize) -> Ty {
    let mut entries: crate::ty::Entries = self.classes[id]
      .attrs
      .iter()
      .map(|(name, value)| {
        let entry = Entry {
          value: value.clone(),
          present: true,
        };
        (crate::ty::Key::Str(name.clone().into()), entry)
      })
      .collect();
    add_implicit(&mut entries, &self.namespace_implicit(id));
    if self.classes[id].docstring {
      add_implicit(&mut entries, &[("__doc__", Ty::Str(None), true)]);
    }
    self.alloc(Ty::dict_of(entries))
  }

  /// Calls `func`, a method of a metaclass, as the class statement `def` does; what is found
  /// to fail is reported at the class's name. `None` if it was not followed: then it runs
  /// unseen.
  fn metaclass_call(&mut self, func: usize, args: Vec<Ty>, at: TextRange) -> Option<Ty> {
    if self.following.depth > 0 {
      let given = self.call_value(func, args);
      if given.is_none() {
        self.run_unseen(func);
      }
      return given;
    }
    let (given, failures, may_fail) = self.as_outermost_call(|this| this.call_value(func, args));
    self.report_followed(
      at,
      failures,
      may_fail,
      &Followed {
        fails: "making the class fails",
        may_fail: "making the class may fail",
        how: "following its metaclass",
      },
    );
    if given.is_none() {
      self.run_unseen(func);
    }
    given
  }

  /// What class `id` is now that its metaclass has been followed: nothing about it is
  /// unknown on account of the metaclass, save what the metaclass itself defines. `opaque`
  /// and `checks_instances` are what its bases make of it.
  pub(super) fn made_class(&mut self, id: usize, opaque: bool, checks_instances: bool) {
    let Some(metaclass) = self.classes[id].metaclass else {
      return;
    };
    let defines = |this: &Self, name: &str| {
      this.classes[metaclass]
        .mro
        .iter()
        .any(|class| this.classes[*class].attrs.contains_key(name))
    };
    // Calling the class runs `type.__call__`: `__new__` and `__init__`, unless the metaclass
    // says otherwise.
    let called = defines(self, "__call__");
    let reads_hooked = defines(self, "__getattribute__") || defines(self, "__getattr__");
    let checks = defines(self, "__instancecheck__") || defines(self, "__subclasscheck__");
    let own_new = self.classes[id].attrs.contains_key("__new__")
      || self.classes[id].mro[1..]
        .iter()
        .any(|base| self.classes[*base].construction_unknown);
    // The special methods the metaclass defines run when Python applies an operation to the
    // class (data model 3.3): calling it, `len`, `repr` and the like are not followed there,
    // so each may run at any time. Not making the class: `__new__` and `__init__` were
    // followed. Not `isinstance` and `issubclass`, whose hooks are followed where they are
    // called (`checked_by_hook`), nor its other methods, which are the class's attributes and
    // run only when called through it, except `mro`, which Python calls itself.
    let hooks: Vec<usize> = self
      .methods_of(metaclass)
      .into_iter()
      .filter(|method| {
        let name = self.def(*method).name.as_str();
        (is_special(name) || name == "mro")
          && !matches!(
            name,
            "__new__" | "__init__" | "__instancecheck__" | "__subclasscheck__"
          )
      })
      .collect();
    for hook in hooks {
      self.release_function(hook);
    }
    let info = &mut self.classes[id];
    info.outside = false;
    info.trusted = info.mro.clone();
    info.opaque = opaque || info.handed_on || info.replaced || reads_hooked;
    info.checks_instances = checks_instances || checks;
    if !called && !own_new {
      info.construction_unknown = false;
      info.made_by_metaclass = false;
    }
  }

  /// Class `id` has a metaclass that was not followed, though it may inherit from classes
  /// whose metaclass was: what made it is not known, as for any class a metaclass makes. The
  /// statement called the metaclass, which may be the project's, once, for this class
  /// (3.3.3.3): its `__new__` and `__init__` run for it without being followed. That does not
  /// hand the metaclass on: it, and the classes it made before, keep what they have.
  /// `called` is false where the statement's call of it was not made yet (see
  /// [`Made::NotCalled`]); what fails in it is reported `at`.
  pub(super) fn unmade_class(
    &mut self,
    id: usize,
    first_base: Option<usize>,
    listed: usize,
    called: bool,
    given: Option<Ty>,
    at: TextRange,
  ) {
    let Some(metaclass) = self.classes[id].metaclass else {
      return;
    };
    if !called {
      self.metaclass_called_for_unknown(metaclass, id, given, at);
    }
    let info = &self.classes[id];
    if info.outside {
      return;
    }
    let mut trusted = vec![id];
    match first_base {
      Some(base) if listed == 1 => trusted.extend(self.classes[base].trusted.iter().copied()),
      Some(base) => trusted.push(base),
      None => {}
    }
    let own_new = info.attrs.contains_key("__new__");
    let info = &mut self.classes[id];
    info.outside = true;
    info.opaque = true;
    info.checks_instances = true;
    info.trusted = trusted;
    info.construction_unknown = true;
    info.made_by_metaclass = !own_new;
  }

  /// Metaclass `metaclass`, if it is the project's, may be the one a class statement calls for
  /// class `class`, which it does not make as followed (3.3.3.3): the bases it is handed are
  /// not known. Its `__new__` is called with the metaclass, the class's name, bases not known
  /// and the namespace, `given` or what the body gave, and `__init__` with the class
  /// `__new__` gave; `type.__new__` there makes `class`, as for a metaclass that is followed.
  /// `__prepare__` runs without being followed. Nothing else is done to the metaclass: it is
  /// not handed on. What fails is reported `at`.
  pub(super) fn metaclass_called_for_unknown(
    &mut self,
    metaclass: usize,
    class: usize,
    given: Option<Ty>,
    at: TextRange,
  ) {
    if !self.classes[metaclass].metatype {
      return;
    }
    if let Some(Ty::Function { id: prepare, .. }) = self.class_attribute(metaclass, "__prepare__").cloned() {
      self.run_unseen(prepare);
    }
    let metaclass_ty = Ty::Class {
      id: metaclass,
      name: self.class_name(metaclass).into(),
    };
    let name = Ty::Str(Some(self.classes[class].name.clone().into()));
    let namespace = match given {
      Some(given) => given,
      None => self.class_namespace(class),
    };
    let held = self.load(&namespace);
    let made = match self.class_attribute(metaclass, "__new__").cloned() {
      Some(Ty::Function { id: new, .. }) => {
        self.making_class.push(Making {
          class,
          namespace: namespace.clone(),
          held,
        });
        let args = vec![metaclass_ty, name.clone(), Ty::External, namespace.clone()];
        let made = self.metaclass_call(new, args, at);
        self.making_class.pop();
        made.unwrap_or(Ty::External)
      }
      _ => Ty::Class {
        id: class,
        name: self.class_name(class).into(),
      },
    };
    if made == Ty::Never {
      return;
    }
    if let Some(Ty::Function { id: init, .. }) = self.class_attribute(metaclass, "__init__").cloned() {
      let args = vec![made, name, Ty::External, namespace];
      self.metaclass_call(init, args, at);
    }
  }

  /// `type.__new__(cls, name, bases, namespace)`, or `super(M, cls).__new__(...)`, while a
  /// metaclass that is followed makes a class: that class, as the class statement wrote it.
  /// Given a namespace other than the one the class statement gave, or that one changed, the
  /// class may have anything under any name.
  /// `object` is what `__new__` is read from, or `None` where the callee is already known to
  /// be `type.__new__`.
  pub(super) fn type_new(&mut self, object: Option<ExprId>, args: &[ExprId]) -> Option<Ty> {
    let making = self.making_class.last()?;
    let (class, namespace, held) = (making.class, making.namespace.clone(), making.held.clone());
    let module = self.module;
    let makes_type = match object.map(|object| (object, &module.exprs[object])) {
      None => true,
      Some((object, Expr::Name(name))) => name == "type" && self.names_builtin(object, "type"),
      Some((_, Expr::Call { callee, .. })) => {
        matches!(&module.exprs[*callee], Expr::Name(name) if name == "super")
      }
      _ => false,
    };
    let [cls, _, _, given, ..] = args else {
      return None;
    };
    // Looked at before anything is evaluated: if this is not it, the call is inferred as
    // any other.
    if !makes_type || !matches!(&module.exprs[*cls], Expr::Name(_)) {
      return None;
    }
    // `super(M, cls).__new__` is the `__new__` of the next class after `M` in `cls`'s order
    // (Library Reference, `super`): `type`'s only where no class of the project after `M`
    // defines one, as a metaclass built on another of the project's does.
    if let Some(object) = object
      && let Expr::Call { args: super_args, .. } = &module.exprs[object]
    {
      let after = match super_args.first() {
        Some(named) => match self.peek_held(*named) {
          Some(Ty::Class { id, .. }) => Some(id),
          _ => None,
        },
        None => self
          .fn_stack
          .last()
          .and_then(|frame| frame.func)
          .and_then(|func| self.functions[func].class),
      };
      let Some(Ty::Class { id: metaclass, .. }) = self.peek_held(*cls) else {
        return None;
      };
      let order = &self.classes[metaclass].mro;
      let at = after.and_then(|after| order.iter().position(|class| *class == after))?;
      if order[at + 1..]
        .iter()
        .any(|class| self.own_class_attribute(*class, "__new__").is_some())
      {
        return None;
      }
    }
    let cls = self.infer_expr(*cls);
    let Ty::Class { id: metaclass, .. } = cls else {
      return None;
    };
    if !self.classes[metaclass].metatype {
      return None;
    }
    for arg in &args[1..] {
      self.infer_expr(*arg);
    }
    let given = self.infer_expr(*given);
    let loaded = self.load(&given);
    if given != namespace || loaded != held {
      // A namespace followed key by key: the class has what it holds, and not what it no
      // longer does. Otherwise any of its attributes may be something else.
      match loaded.entries() {
        Some(entries) if Ty::all_named(entries) => {
          let made = Ty::Class {
            id: class,
            name: self.class_name(class).into(),
          };
          for (name, entry) in entries {
            let name = name.name().unwrap_or_default();
            // What Python put there, which the metaclass left as it was.
            if self
              .namespace_implicit(class)
              .iter()
              .any(|(implicit, value, _)| *implicit == name && entry.value == *value)
              && !self.classes[class].attrs.contains_key(name)
            {
              continue;
            }
            // Put in on some paths only: what it was given, or what the class had, which may
            // be nothing. What may have been put in place of what the body gave is either.
            let value = match entry.present {
              true => entry.value.clone(),
              false => {
                let before = self.own_class_attribute(class, name);
                Ty::union([entry.value.clone(), before.unwrap_or(Ty::Absent)])
              }
            };
            if self.classes[class].attrs.get(name) != Some(&value) {
              self.write_attribute(&made, name, &value, true);
            }
          }
          let gone: Vec<String> = self.classes[class]
            .attrs
            .keys()
            .filter(|name| !entries.contains_key(&crate::ty::Key::Str((*name).clone().into())))
            .cloned()
            .collect();
          // Not there on this path: `Never` in what the path wrote on the class.
          for name in gone {
            if !self.scope.is_forgetting() {
              let before = self.own_class_attribute(class, &name);
              self.scope.note_class_attr_before(class, &name, before);
              self.scope.set_class_attr(class, &name, Ty::Never);
            } else if !self.classes[class].volatile.contains(&name) {
              crate::heap::giving_up_for("taken out of its namespace by its metaclass, in a body that may run at any time", || {
                self.note_class_attr_given_up(class, &name)
              });
              self.classes[class].volatile.push(name);
            }
          }
        }
        _ => self.set_by_name(class),
      }
    }
    Some(Ty::Class {
      id: class,
      name: self.class_name(class).into(),
    })
  }

  /// The class `type(name, bases, namespace)` makes where what it inherits from is not known
  /// (`name` written at `at`): one that inherits from something not known, as a class
  /// statement with such a base makes, which holds the names the namespace held, what each
  /// holds not known (what made it may have changed them), and whose objects are made by what
  /// is not known. The same call makes the same class.
  pub(super) fn opaque_type(&mut self, at: ExprId, name: &Ty, namespace: &Ty) -> Ty {
    let made_name = match name {
      Ty::Str(Some(name)) => name.to_string(),
      _ => "type".to_string(),
    };
    let names: Vec<String> = match self.load(namespace).entries() {
      Some(entries) if Ty::all_named(entries) => entries
        .keys()
        .filter_map(|key| key.name().map(str::to_string))
        .collect(),
      _ => Vec::new(),
    };
    let site = (self.current, at);
    if let Some(&made) = self.defined.opaque_types.get(&site) {
      let info = &mut self.classes[made];
      // First made where the name was not known (in the function's own check, say).
      if info.name == "type" {
        info.name = made_name.to_string();
      }
      for attr in names {
        info.attrs.entry(attr).or_insert(Ty::External);
      }
      return Ty::Class {
        id: made,
        name: self.class_name(made).into(),
      };
    }
    let id = self.classes.len();
    let made = super::ClassInfo {
      dunder_module: self.dunder_name_here(),
      plainly_outside: false,
      module: self.current,
      name: made_name.clone(),
      attrs: names.into_iter().map(|attr| (attr, Ty::External)).collect(),
      mro: vec![id],
      bases: None,
      opaque: true,
      holds_dict: false,
      wraps_function: None,
      library_bases: None,
      why: None,
      attr_why: Default::default(),
      reads_hooked: false,
      getattr_hooked: false,
      writes_hooked: false,
      construction_unknown: true,
      made_by_metaclass: false,
      metaclass: None,
      made_by: None,
      strings: Vec::new(),
      plain_values: Vec::new(),
      volatile: Vec::new(),
      written_in_bodies: Vec::new(),
      metatype: false,
      set_by_name: false,
      checks_instances: true,
      patches: 0,
      outside: true,
      trusted: vec![id],
      replaced: false,
      handed_on: false,
      made_once: false,
      declared: IndexMap::default(),
      declared_in_body: Default::default(),
      says_get: false,
      decorated: false,
      dataclass: false,
      docstring: false,
      changed_in_project: false,
      slots: Vec::new(),
      slots_unknown: true,
      test_case: None,
      skipped: false,
      unknown_base: true,
      impure_writes: Vec::new(),
      attrs_given_up: 0,
    };
    self.classes.push(made);
    self.defined.opaque_types.insert(site, id);
    Ty::Class {
      id,
      name: made_name.into(),
    }
  }

  /// `meta(name, bases, namespace)`, while a metaclass makes a class from `namespace`: what
  /// Python makes of it, the same class, its metaclass now `meta`, one of the project's, and
  /// its bases `bases` (written out, classes of the project's, perhaps none), followed as the
  /// class statement follows a metaclass. `six.with_metaclass` gives a class a base whose
  /// metaclass's `__new__` does this. `None`, with nothing evaluated, for anything else.
  pub(super) fn remake_class(&mut self, call: ExprId, callee: ExprId, args: &[ExprId]) -> Option<Ty> {
    let [name, bases, namespace] = args else {
      return None;
    };
    let Some(Ty::Class { id: meta, .. }) = self.peek_name(callee) else {
      return None;
    };
    let making = self.making_class.last()?;
    let (class, held) = (making.class, making.held.clone());
    if !self.classes[meta].metatype
      || self.classes[meta].replaced
      || self.peek_name(*namespace).as_ref() != Some(&making.namespace)
      || self.load(&making.namespace) != held
    {
      return None;
    }
    let Some(Ty::Tuple(items)) = self.peek_name(*bases) else {
      return None;
    };
    let mut base_ids = Vec::new();
    for item in &items {
      match item {
        Ty::Class { id, .. } if !self.classes[*id].metatype => base_ids.push(*id),
        _ => return None,
      }
    }
    let class_name = match self.peek_name(*name) {
      Some(Ty::Str(Some(name))) => name,
      _ => self.class_name(class).into(),
    };
    let mro = super::linearize(class, &base_ids, &self.classes)?;
    for arg in args {
      self.infer_expr(*arg);
    }
    self.infer_expr(callee);
    let outside = base_ids.iter().any(|base| self.classes[*base].outside);
    // `meta(name, bases, namespace)` picks the most derived of `meta` and what made the bases.
    let mut candidates = vec![Ty::Class {
      id: meta,
      name: self.class_name(meta).into(),
    }];
    let mut made_by = Some(());
    for base in &base_ids {
      match &self.classes[*base].made_by {
        Some(maker) => candidates.push(maker.clone()),
        None => made_by = None,
      }
    }
    let made_by = made_by.and_then(|()| self.most_derived(&candidates));
    let info = &mut self.classes[class];
    info.metaclass = Some(meta);
    info.made_by = made_by;
    info.trusted = match outside {
      true => vec![class],
      false => mro.clone(),
    };
    info.mro = mro;
    info.bases = Some(base_ids.clone());
    info.outside = outside;
    let namespace_ty = self.making_class.last()?.namespace.clone();
    let at = self.module.span(call);
    let made = self.make_class(class, &class_name, at, &base_ids, None, Some(namespace_ty), true);
    Some(match made {
      Made::Made => Ty::Class {
        id: class,
        name: class_name,
      },
      Made::Raised => Ty::Never,
      Made::Unmade | Made::NotCalled => Ty::External,
    })
  }

  /// `type.__new__(M, name, bases, namespace)` where no metaclass is making a class: the class
  /// `type` makes, of metaclass `M`, one of the project's that is followed, with `bases`
  /// (written out, classes of the project's, perhaps none) and a namespace followed key by key
  /// that refers to no object. `M` itself does not run: `type.__new__` is called, not `M`.
  /// `six.with_metaclass` makes its base this way. The same call makes the same class each
  /// time it is evaluated. `None`, with nothing evaluated, for anything else.
  pub(super) fn type_new_outside(&mut self, object: Option<ExprId>, args: &[ExprId]) -> Option<Ty> {
    let module = self.module;
    let is_type = object.is_none_or(|object| {
      matches!(&module.exprs[object], Expr::Name(name) if name == "type")
        && self.names_builtin(object, "type")
    });
    let [cls, name, bases, namespace] = args else {
      return None;
    };
    if !is_type {
      return None;
    }
    let Some(Ty::Class { id: metaclass, .. }) = self.peek_name(*cls) else {
      return None;
    };
    if !self.classes[metaclass].metatype || self.classes[metaclass].replaced {
      return None;
    }
    let Expr::Tuple(items) = &module.exprs[*bases] else {
      return None;
    };
    let mut base_ids = Vec::new();
    for item in items {
      match self.peek_name(*item) {
        Some(Ty::Class { id, .. })
          if !self.classes[id].metatype && !self.classes[id].replaced && !self.classes[id].set_by_name =>
        {
          base_ids.push(id)
        }
        _ => return None,
      }
    }
    let name_ty = self.infer_expr(*name);
    self.infer_expr(*cls);
    self.infer_expr(*bases);
    let namespace_ty = self.read_only(*namespace);
    let loaded = self.load(&namespace_ty);
    let plain = |value: &Ty| !value.holds_objects();
    let attrs: IndexMap<String, Ty> = match loaded.entries() {
      Some(entries)
        if Ty::all_named(entries) && entries.values().all(|entry| entry.present && plain(&entry.value)) =>
      {
        entries
          .iter()
          .map(|(name, entry)| (name.name().unwrap_or_default().to_string(), entry.value.clone()))
          .collect()
      }
      _ => return Some(Ty::External),
    };
    let made_name = match &name_ty {
      Ty::Str(Some(name)) => name.clone(),
      _ => self.class_name(metaclass).into(),
    };
    let site = (self.current, *name, metaclass, base_ids.clone());
    if let Some(&made) = self.defined.types_made_with.get(&site) {
      // Made before: what it holds is what any of the calls gave it.
      let info = &mut self.classes[made];
      for (attr, value) in &attrs {
        match info.attrs.get_mut(attr) {
          Some(existing) if existing == value => {}
          Some(existing) => *existing = Ty::External,
          None => {
            info.opaque = true;
            info.attrs.insert(attr.clone(), Ty::External);
          }
        }
      }
      return Some(Ty::Class {
        id: made,
        name: self.class_name(made).into(),
      });
    }
    let id = self.classes.len();
    let mro = super::linearize(id, &base_ids, &self.classes)?;
    let of_bases = |pick: fn(&super::ClassInfo) -> bool| base_ids.iter().any(|base| pick(&self.classes[*base]));
    let outside = of_bases(|info| info.outside);
    let trusted = match outside {
      true => vec![id],
      false => mro.clone(),
    };
    let made = super::ClassInfo {
      dunder_module: self.dunder_name_here(),
      plainly_outside: false,
      module: self.current,
      name: made_name.to_string(),
      attrs: attrs.into(),
      bases: Some(base_ids.clone()),
      mro,
      opaque: of_bases(|info| info.opaque),
      holds_dict: false,
      wraps_function: None,
      library_bases: None,
      why: None,
      attr_why: Default::default(),
      reads_hooked: of_bases(|info| info.reads_hooked),
      getattr_hooked: of_bases(|info| info.getattr_hooked),
      writes_hooked: of_bases(|info| info.writes_hooked),
      construction_unknown: of_bases(|info| info.construction_unknown),
      made_by_metaclass: false,
      metaclass: Some(metaclass),
      made_by: Some(Ty::Class {
        id: metaclass,
        name: self.class_name(metaclass).into(),
      }),
      strings: Vec::new(),
      plain_values: Vec::new(),
      volatile: Vec::new(),
      written_in_bodies: Vec::new(),
      metatype: false,
      set_by_name: false,
      checks_instances: of_bases(|info| info.checks_instances),
      patches: 0,
      outside,
      trusted,
      replaced: false,
      handed_on: false,
      made_once: false,
      declared: IndexMap::default(),
      declared_in_body: Default::default(),
      says_get: false,
      decorated: false,
      dataclass: false,
      docstring: false,
      changed_in_project: false,
      slots: Vec::new(),
      slots_unknown: false,
      test_case: None,
      skipped: false,
      unknown_base: false,
      impure_writes: Vec::new(),
      attrs_given_up: 0,
    };
    self.classes.push(made);
    self.defined.types_made_with.insert(site, id);
    Some(Ty::Class {
      id,
      name: made_name,
    })
  }

  /// `type(name, bases, namespace)`, making a class as a class statement would (3.3.3): one
  /// class of the project's for a base, made by `type` itself, and a namespace followed key by
  /// key, whose values the class holds as a class body's (functions, closures, other objects:
  /// `type` hands them nothing, and calls nothing on them but `__set_name__`). A key that is
  /// not a string known gives the class an attribute under
  /// a name not known: the class has names that are not known (see `TyCheck::set_by_name`),
  /// and the base, which the namespace goes nowhere near, is as it was. The same call makes
  /// the same class each time it is evaluated, holding what any of them held. `None`, with
  /// nothing evaluated, for anything else.
  pub(super) fn make_type(&mut self, name: ExprId, bases: ExprId, namespace: ExprId) -> Option<Ty> {
    let base = match self
      .peek_name(bases)
      .or_else(|| match &self.module.exprs[bases] {
        Expr::Tuple(items) => {
          let [item] = items.as_slice() else {
            return None;
          };
          self.peek_held(*item).map(|base| Ty::Tuple(vec![base]))
        }
        _ => None,
      })? {
      Ty::Tuple(items) => match items.as_slice() {
        [Ty::Class { id, .. }] => *id,
        _ => return None,
      },
      _ => return None,
    };
    // Made by `type`, or by a metaclass of the project's that is followed, which `type` hands
    // the making to.
    let metaclass = {
      let info = &self.classes[base];
      if info.metatype || info.replaced || info.set_by_name {
        return None;
      }
      match info.metaclass {
        None => None,
        Some(metaclass) if self.classes[metaclass].metatype => Some(metaclass),
        Some(_) => return None,
      }
    };
    let name_ty = self.infer_expr(name);
    self.infer_expr(bases);
    let namespace_ty = if metaclass.is_some() {
      self.infer_expr(namespace)
    } else {
      self.read_only(namespace)
    };
    // Read from the store as they are: there is a class, inheriting from the base, whatever the
    // namespace holds. What was taken on trust is what its attributes are, not the class.
    let loaded = self.scope.heap.load(&namespace_ty);
    let on_trust = self.scope.heap.is_declared(&namespace_ty);
    // What runs for a class made, that is not followed here.
    let hooked = |this: &Self, value: &Ty| {
      let value = value.undeclared_member();
      let members = match &value {
        Ty::Union(members) => &members[..],
        value => std::slice::from_ref(value),
      };
      members.iter().any(|member| {
        this
          .scope
          .heap
          .load(&member.undeclared_member())
          .instance_class()
          .is_some_and(|class| this.class_attribute(class, "__set_name__").is_some())
      })
    };
    let subclass_hook = self.classes[base]
      .mro
      .iter()
      .any(|class| self.classes[*class].attrs.contains_key("__init_subclass__"));
    // Known only by its types, the namespace's keys may still each be known: the class is
    // given each of those names, where the dict holds it, and no other (`type` sets each key
    // of the namespace as an attribute, Library Reference).
    let keys_named = match &loaded {
      Ty::Dict {
        key, entries: None, ..
      } => super::call::literal_strs(key),
      _ => None,
    };
    let names_unknown = match &loaded {
      Ty::Dict { entries: None, .. } => keys_named.is_none(),
      loaded => loaded.entries().is_some_and(|entries| !Ty::all_named(entries)),
    };
    // In the namespace on some paths only: the class has it there, and not elsewhere.
    let held = |entry: &crate::ty::Entry| match entry.present {
      true => entry.value.clone(),
      false => Ty::union([entry.value.clone(), Ty::Absent]),
    };
    let mut attrs: IndexMap<String, Ty> = match &loaded {
      Ty::Dict {
        value,
        entries: None,
        known,
        ..
      } if !subclass_hook && !hooked(self, value) =>
      {
        let maybe = Ty::union([(**value).clone(), Ty::Absent]);
        let mut attrs: IndexMap<String, Ty> = keys_named
          .iter()
          .flatten()
          .map(|name| (name.clone(), maybe.clone()))
          .collect();
        // Those it is known to hold, whatever else it may.
        for (name, entry) in known.iter().flat_map(|known| known.iter()) {
          if let Some(name) = name.name() {
            attrs.insert(name.to_string(), held(entry));
          }
        }
        attrs
      }
      _ => match loaded.entries() {
        Some(entries)
          if !subclass_hook
            && entries
              .values()
              .all(|entry| !hooked(self, &entry.value)) =>
        {
          entries
            .iter()
            .filter_map(|(name, entry)| Some((name.name()?.to_string(), held(entry))))
            .collect()
        }
        // Evaluated now, and made the old way: the namespace is handed to code not followed.
        _ => {
          self.escape(&namespace_ty);
          let base = Ty::Class {
            id: base,
            name: self.class_name(base).into(),
          };
          self.escape(&base);
          return Some(Ty::External);
        }
      },
    };
    if on_trust {
      for value in attrs.values_mut() {
        *value = std::mem::replace(value, Ty::Never).declared();
      }
    }
    let made_name = match &name_ty {
      Ty::Str(Some(name)) => name.clone(),
      _ => self.class_name(base).into(),
    };
    // Each call makes a class of its own (Library Reference, `type`). Those one call site
    // makes are taken as one, as for a loop, but not those it can tell apart: made from
    // another base, or under another name.
    let site = (
      self.current,
      name,
      !self.undo.activation_marks.is_empty(),
      base,
      made_name.to_string(),
    );
    if let Some(&made) = self.defined.made_types.get(&site)
      && metaclass.is_none()
    {
      // Made before: what it holds is what any of the calls gave it.
      let info = &mut self.classes[made];
      for (attr, value) in &attrs {
        match info.attrs.get_mut(attr) {
          Some(existing) if existing == value => {}
          Some(existing) => *existing = Ty::External,
          None => {
            info.opaque = true;
            info.attrs.insert(attr.clone(), Ty::External);
          }
        }
      }
      if names_unknown && !self.classes[made].set_by_name {
        self.set_by_name(made);
      }
      return Some(Ty::Class {
        id: made,
        name: self.class_name(made).into(),
      });
    }
    if let Some(&made) = self.defined.made_types.get(&site) {
      // Made by the metaclass again, as the same class.
      self.classes[made].attrs = attrs.into();
      if names_unknown && !self.classes[made].set_by_name {
        self.set_by_name(made);
      }
      self.made_by(made, &made_name, name, base, &namespace_ty);
      return Some(Ty::Class {
        id: made,
        name: made_name,
      });
    }
    let id = self.classes.len();
    let info = &self.classes[base];
    let mro = super::linearize(id, &[base], &self.classes)?;
    let trusted = if info.outside {
      std::iter::once(id)
        .chain(info.trusted.iter().copied())
        .collect()
    } else {
      mro.clone()
    };
    let made = super::ClassInfo {
      dunder_module: self.dunder_name_here(),
      plainly_outside: info.plainly_outside,
      module: self.current,
      name: made_name.to_string(),
      attrs: attrs.into(),
      bases: Some(vec![base]),
      mro,
      opaque: info.opaque,
      holds_dict: info.holds_dict,
      wraps_function: info.wraps_function,
      library_bases: info.library_bases.clone(),
      why: None,
      attr_why: Default::default(),
      reads_hooked: info.reads_hooked,
      getattr_hooked: info.getattr_hooked,
      writes_hooked: info.writes_hooked,
      construction_unknown: info.construction_unknown,
      made_by_metaclass: info.made_by_metaclass && metaclass.is_some(),
      metaclass,
      made_by: info.made_by.clone(),
      strings: Vec::new(),
      plain_values: Vec::new(),
      volatile: Vec::new(),
      written_in_bodies: Vec::new(),
      metatype: false,
      set_by_name: false,
      checks_instances: info.checks_instances,
      patches: 0,
      outside: info.outside,
      trusted,
      replaced: false,
      handed_on: false,
      made_once: false,
      declared: IndexMap::default(),
      declared_in_body: Default::default(),
      says_get: false,
      decorated: false,
      dataclass: false,
      docstring: false,
      changed_in_project: false,
      slots: Vec::new(),
      slots_unknown: false,
      test_case: None,
      skipped: false,
      unknown_base: false,
      impure_writes: Vec::new(),
      attrs_given_up: 0,
    };
    self.classes.push(made);
    self.defined.made_types.insert(site, id);
    if names_unknown {
      self.set_by_name(id);
    }
    if metaclass.is_some() && self.made_by(id, &made_name, name, base, &namespace_ty) == Made::Raised {
      return Some(Ty::Never);
    }
    Some(Ty::Class {
      id,
      name: made_name,
    })
  }

  /// Class `id`, which `type(name, (base,), namespace)` makes, made by its metaclass: its
  /// `__new__`, not its `__init__` (`type.__call__` runs `type`'s). What fails is reported at
  /// the name.
  fn made_by(&mut self, id: usize, class_name: &str, name: ExprId, base: usize, namespace: &Ty) -> Made {
    let at = self.module.span(name);
    let made = self.make_class(id, class_name, at, &[base], None, Some(namespace.clone()), false);
    if made == Made::Raised {
      return made;
    }
    if made == Made::Made {
      let (opaque, checks_instances) = {
        let info = &self.classes[base];
        (info.opaque, info.checks_instances)
      };
      self.made_class(id, opaque, checks_instances);
    } else {
      self.unmade_class(id, Some(base), 1, made == Made::NotCalled, Some(namespace.clone()), at);
    }
    made
  }

  /// Class `class` is given attributes under names that are not known: see
  /// [`super::ClassInfo::set_by_name`].
  pub(super) fn set_by_name(&mut self, class: usize) {
    self.undo_mark_class(class);
    self.classes[class].set_by_name = true;
    crate::heap::giving_up_for(
      "given attributes under names that are not known (by `setattr`, or its metaclass)",
      || self.note_class_given_up(class),
    );
    self.patch_class(class);
  }

  /// Whether `setattr(held, name, value)`, with a name that is not written out, is followed:
  /// `held` is a class of the project, or one object of one, whose class runs nothing it
  /// does not define when an attribute is assigned.
  pub(super) fn set_by_name_followed(&self, held: &Ty) -> bool {
    match held {
      Ty::Class { .. } => true,
      Ty::Module(name) => self.index.module(name).is_some(),
      Ty::Ref(target) if !self.scope.heap.is_summary(*target) => {
        let Ty::Instance { class, .. } = self.scope.heap.contents(*target) else {
          return false;
        };
        let info = &self.classes[class];
        // `__getattr__` has no say in what is assigned: only bases not seen may.
        !info.writes_hooked
          && !self.bases_hidden(class)
          && self
            .write_hooks(held, class)
            .iter()
            .all(|hook| !matches!(hook, Ty::External))
      }
      _ => false,
    }
  }

  /// What class `class` has that runs when an attribute of `held`, one of its objects, is
  /// assigned under its name: a property, or a descriptor with `__set__`.
  fn write_hooks(&self, held: &Ty, class: usize) -> Vec<Ty> {
    let mut hooks = Vec::new();
    for base in &self.classes[class].mro {
      for name in self.classes[*base].attrs.keys() {
        if !super::is_dunder(name) && self.write_is_hooked(held, name) {
          hooks.push(
            self
              .class_attribute(class, name)
              .cloned()
              .unwrap_or(Ty::External),
          );
        }
      }
    }
    hooks
  }

  /// `setattr(object, name, value)`, each worked out: `object` to `object_ty`, `attr` to
  /// `name`. Under a name that is not known, on a class, see [`super::ClassInfo::set_by_name`];
  /// on an object, any attribute it has may be the one given the value, and it may gain
  /// another; where what that does is not followed ([`Self::set_by_name_followed`]), the
  /// object and the value are handed on.
  pub(super) fn setattr_by_name(
    &mut self,
    object: ExprId,
    object_ty: Ty,
    attr: ExprId,
    name: Ty,
    value: Ty,
  ) -> Ty {
    // On no path at all (the body of a loop over nothing).
    if value == Ty::Never {
      return Ty::None;
    }
    // A name that is certainly not a string (`None`, a number) raises `TypeError`: that path
    // goes no further, and the name is one of the others (peewee's `pk_name`, `"id"` or `None`
    // where the primary key is `False`, which a test after it rules out).
    let name = match name {
      Ty::Union(members) => Ty::union(members.into_iter().filter(|member| {
        !matches!(
          member,
          Ty::None | Ty::Int(_) | Ty::Float(_) | Ty::Bool(_) | Ty::Tuple(_)
        )
      })),
      name => name,
    };
    if name == Ty::Never {
      return Ty::Never;
    }
    if let Ty::Str(Some(name)) = name {
      if !matches!(&self.module.exprs[attr], Expr::Str(_)) {
        self.given_unseen.names_worked_out.insert(name.to_string());
      }
      self.assign_attribute_of(object, object_ty, &name, value);
      return Ty::None;
    }
    // One of a few: each is the one on a path of its own.
    if let Some(names) = name.key_strings()
      && !names.is_empty()
    {
      let before = self.scope.clone();
      let mut states = Vec::new();
      for name in names {
        self.given_unseen.names_worked_out.insert(name.to_string());
        self.scope = before.clone();
        self.as_one_of_several(|this| {
          this.assign_attribute_of(object, object_ty.clone(), &name, value.clone());
        });
        states.push(std::mem::replace(&mut self.scope, before.clone()));
      }
      let mut states = states.into_iter();
      if let Some(first) = states.next() {
        self.scope = first;
      }
      for state in states {
        self.scope.merge_as(state, Cause::Ordinary(self.depth()));
      }
      self.scope.leave_conditions(self.depth());
      return Ty::None;
    }
    self.note_given_unseen_names(&object_ty);
    if !self.set_by_name_followed(&object_ty) {
      // It may run a `__setattr__`, or a setter, that is not followed.
      self.may_raise_anything();
      self.escape_expr(object, &object_ty);
      self.escape(&value);
      return Ty::None;
    }
    // A name the class was found not to have: the value adds an attribute, and replaces none.
    if let (Ty::Class { id, .. }, Expr::Name(name)) = (&object_ty, &self.module.exprs[attr])
      && self.scope.lacking(name, *id)
    {
      let id = *id;
      let given = match self.given_by_name(id) {
        Some(given) => given.join(&value),
        None => Ty::union([value, Ty::Absent]),
      };
      self.given_unseen.by_name_seen.insert(id);
      self.scope.note_class_attr_before(id, super::GIVEN_BY_NAME, None);
      self.scope.set_class_attr(id, super::GIVEN_BY_NAME, given);
      // Which classes' names those were, if the name was taken from one's `__dict__`.
      let from = match self.scope.named_from(name) {
        Some(classes) => Ty::union(classes.iter().cloned()),
        None => Ty::External,
      };
      let ever = match self.given_unseen.from_ever.get(&id) {
        Some(earlier) => Ty::union([earlier.clone(), from.clone()]),
        None => from.clone(),
      };
      self.given_unseen.from_ever.insert(id, ever);
      let from = match self
        .scope
        .class_attr(id, super::GIVEN_FROM)
        .or_else(|| self.classes[id].attrs.get(super::GIVEN_FROM))
      {
        Some(earlier) => Ty::union([earlier.clone(), from]),
        None => from,
      };
      self.scope.note_class_attr_before(id, super::GIVEN_FROM, None);
      self.scope.set_class_attr(id, super::GIVEN_FROM, from);
      self.patch_class(id);
      return Ty::None;
    }
    match object_ty {
      Ty::Class { id, .. } => self.set_by_name(id),
      // A module of the project: any name it binds may be the one given the value, and it
      // may be given one it does not (see `TyCheck::given_attributes_unseen`).
      Ty::Module(name) => {
        if let Some(module) = self.index.module(&name) {
          self.namespace_rebound(module, &value);
        }
      }
      Ty::Ref(target) => {
        // Any setter may be the one that runs.
        if let Ty::Instance { class, .. } = self.scope.heap.contents(target) {
          for hook in self.write_hooks(&object_ty, class) {
            let mut functions = Vec::new();
            match &hook {
              Ty::Ref(descriptor) => {
                if let Ty::Instance { class, .. } = self.scope.heap.contents(*descriptor)
                  && let Some(Ty::Function { id, .. }) = self.class_attribute(class, "__set__")
                {
                  functions.push(*id);
                }
              }
              hook => hook.functions(&mut functions),
            }
            for function in functions {
              self.run_unseen(function);
            }
          }
        }
        if let Ty::Instance {
          class,
          name,
          mut attrs,
          ..
        } = self.scope.heap.contents(target)
        {
          // Which one is a guess: not something to report on as if a path led to it.
          let mut dropped = Vec::new();
          for existing in attrs.values_mut() {
            if *existing != value {
              dropped.push(std::mem::replace(existing, Ty::External));
            }
          }
          let contents = Ty::Instance {
            class,
            name,
            attrs,
            partial: true,
          };
          self.scope.heap.store(target, contents);
          for dropped in dropped {
            self.forget_held(&dropped);
          }
        }
      }
      _ => {}
    }
    // Held under a name that is not known, from where it may be read and changed unseen.
    self.forget_held(&value);
    Ty::None
  }

  /// Whether the metaclass of class `class`, a class of the project, defines how the class
  /// itself behaves as a value: tested, compared, and the like.
  pub(super) fn metaclass_hooks(&self, class: usize) -> bool {
    self.classes[class].metaclass.is_some_and(|metaclass| {
      self.classes[metaclass].mro.iter().any(|class| {
        self.classes[*class].attrs.keys().any(|name| {
          super::is_dunder(name)
            && !matches!(
              name.as_str(),
              "__new__"
                | "__init__"
                | "__repr__"
                | "__str__"
                | "__module__"
                | "__qualname__"
                | "__doc__"
            )
        })
      })
    })
  }

  /// Whether the code of the metaclass of a class `class` inherits from, given attributes
  /// under names that are not known, writes `attr` as a string.
  pub(super) fn named_by_metaclass(&self, class: usize, attr: &str) -> bool {
    self.classes[class]
      .mro
      .iter()
      .filter(|base| self.classes[**base].set_by_name)
      .filter_map(|base| self.classes[*base].metaclass)
      .any(|metaclass| {
        self.classes[metaclass]
          .mro
          .iter()
          .any(|class| self.classes[*class].strings.iter().any(|name| name == attr))
      })
  }

  /// What the metaclass of class `class` has under `attr`, when that is a class of the
  /// project: what the class has, if it does not itself.
  pub(super) fn metaclass_attribute(&self, class: usize, attr: &str) -> Option<Ty> {
    let metaclass = self.classes[class].metaclass?;
    self.class_attribute(metaclass, attr).cloned()
  }

  /// Class `class`'s `__bases__` (data model 3.2, "Custom classes"): the bases it was made
  /// with, `object` where none was listed, where each is a class of the project and none has
  /// been assigned since, or the class handed to code not followed. `None` otherwise.
  pub(super) fn class_bases(&self, class: usize) -> Option<Vec<Ty>> {
    let info = &self.classes[class];
    if info.replaced || info.handed_on || self.scope.class_attr(class, "__bases__").is_some() {
      return None;
    }
    Some(match info.bases.as_deref()? {
      [] => vec![self.object_class()?],
      listed => listed.iter().map(|id| self.class_as_value(*id)).collect(),
    })
  }

  /// Class `class`'s `__mro__` (data model 3.2, `type.mro`): the order `type.mro()` worked
  /// out when the class was made, ending in `object`. Where every class in it has its
  /// `__bases__` known, and what made the class is `type`, `abc.ABCMeta` or a metaclass of the
  /// project that does not define `mro`. `None` otherwise.
  pub(super) fn class_order(&self, class: usize) -> Option<Vec<Ty>> {
    let info = &self.classes[class];
    if !info.mro.iter().all(|member| self.class_bases(*member).is_some()) {
      return None;
    }
    match &info.made_by {
      Some(Ty::Stub(stub)) if matches!(&*stub.name, "builtins.type" | "abc.ABCMeta") => {}
      Some(Ty::Class { id, .. })
        if self.classes[*id].metatype
          && self.classes[*id]
            .mro
            .iter()
            .all(|meta| self.own_class_attribute(*meta, "mro").is_none()) => {}
      _ => return None,
    }
    let mut order: Vec<Ty> = info
      .mro
      .iter()
      .map(|id| Ty::Class {
        id: *id,
        name: self.class_name(*id).into(),
      })
      .collect();
    order.push(self.object_class()?);
    Some(order)
  }

  /// `object`, the class.
  fn object_class(&self) -> Option<Ty> {
    let object = self.stdlib.class_named("builtins", "object")?;
    Some(self.stdlib.value(object))
  }

  /// What the metaclass of class `class` holds under `attr`, when that may be a data
  /// descriptor (a property, or an object whose class has `__set__` or `__delete__`, or a
  /// value not known): reading `attr` from the class goes through it before anything the
  /// class itself holds (3.3.2.3, `type.__getattribute__`).
  pub(super) fn metaclass_data_descriptor(&self, class: usize, attr: &str) -> Option<Ty> {
    if super::is_dunder(attr) {
      return None;
    }
    let found = self.metaclass_attribute(class, attr)?;
    let data = match &found {
      Ty::Descriptor(DescriptorKind::Property(..), _) | Ty::External => true,
      Ty::Ref(crate::ty::ObjectRef {
        kind: crate::ty::ObjectKind::Instance(kind),
        ..
      }) => ["__set__", "__delete__"]
        .iter()
        .any(|hook| self.class_attribute(*kind, hook).is_some()),
      _ => false,
    };
    data.then_some(found)
  }

  /// `cls.__dict__`, for a class of the project: a view of what the class itself holds, not
  /// what it inherits, which cannot be written through. `None` for a class that may hold
  /// what is not known, or answers attribute reads itself. `only_read` where the expression
  /// reading it only reads it: nothing else holds the dict then (see `Heap::alloc_private`).
  pub(super) fn class_dict(&mut self, class: usize, only_read: bool) -> Option<Ty> {
    let info = &self.classes[class];
    if info.outside || info.replaced || info.handed_on || info.reads_hooked {
      return None;
    }
    // Given values under names not known: which names it holds, is not known.
    if self.given_by_name(class).is_some() {
      return None;
    }
    let mut names: Vec<String> = info.attrs.keys().cloned().collect();
    for name in self.scope.class_attr_names(class) {
      if !names.contains(&name) {
        names.push(name);
      }
    }
    // Not those taken out of the namespace it was made from.
    names.retain(|name| self.scope.class_attr(class, name) != Some(&Ty::Never));
    let mut values = Vec::new();
    for name in &names {
      let written = self.scope.class_attr(class, name).cloned();
      let value = match written {
        Some(written) => written,
        None if self.classes[class].volatile.contains(name) => Ty::External,
        None => self.classes[class].attrs[name.as_str()].clone(),
      };
      values.push(value);
    }
    // Given attributes by name, it may hold others, and any of these may be another; so with
    // `__slots__` not written out, each of which puts a descriptor there.
    let info = &self.classes[class];
    if info.set_by_name || info.opaque || info.slots_unknown {
      values.push(Ty::External);
      let contents = Ty::dict(Ty::Str(None), super::collections::element_of(values));
      return Some(match only_read {
        true => self.scope.heap.alloc_private(contents),
        false => self.alloc(contents),
      });
    }
    let mut entries: crate::ty::Entries = names
      .into_iter()
      .zip(values)
      .map(|(name, value)| {
        // Set on some path only: there, or not.
        let entry = match value.without_absent() {
          Some(value) => Entry {
            value,
            present: false,
          },
          None => Entry {
            value,
            present: true,
          },
        };
        (crate::ty::Key::Str(name.into()), entry)
      })
      .collect();
    // What Python puts there besides: where it is from, its docstring (or `None`), and, for
    // a class that is the first of its line to have them, the descriptors of its objects'
    // `__dict__` and `__weakref__` (not on Python 2 for a class with no bases: there or not).
    let doc = match self.classes[class].docstring {
      true => Implicit::Str,
      false => Implicit::None,
    };
    let module = self.classes[class].dunder_module.clone();
    add_implicit(&mut entries, &[("__module__", module, true), ("__doc__", doc.ty(), true)]);
    // `__slots__` puts a descriptor under each name it lists, for the objects' value of it
    // (3.3.2.4): `__dict__` and `__weakref__` get the ones they always have.
    let slots = self.classes[class].slots.clone();
    if !slots.is_empty() {
      let member = self.stub_object("types", "MemberDescriptorType");
      let getset = self.stub_object("types", "GetSetDescriptorType");
      for name in slots {
        let value = match name.as_str() {
          "__dict__" | "__weakref__" => getset.clone(),
          _ => member.clone(),
        };
        let entry = Entry {
          value,
          present: true,
        };
        entries.insert(crate::ty::Key::Str(name.into()), entry);
      }
    }
    let info = &self.classes[class];
    if info.mro.len() == 1 && info.slots.is_empty() && !info.slots_unknown {
      let descriptor = self.stub_object("types", "GetSetDescriptorType");
      for name in ["__dict__", "__weakref__"] {
        let key = crate::ty::Key::Str(name.into());
        let entry = Entry {
          value: descriptor.clone(),
          present: false,
        };
        entries.entry(key).or_insert(entry);
      }
    }
    Some(match only_read {
      true => self.scope.heap.alloc_private(Ty::dict_of(entries)),
      false => self.alloc(Ty::dict_of(entries)),
    })
  }

  /// Infers `expr`, which is only read where it is written: an `object.__dict__` there is
  /// what the object holds, not a way to change it.
  pub(super) fn read_only(&mut self, expr: ExprId) -> Ty {
    self.with(|this| &mut this.usage.reading_dict, Some(self.here(expr)), |this| this.infer_expr(expr)).0
  }

  /// `object.__dict__`, only read, for an object of a class of the project that answers
  /// attribute reads the usual way: a dict of what it holds, which nothing but the expression
  /// reading it holds (see `Heap::alloc_private`). `None` for anything else.
  pub(super) fn object_dict(&mut self, object: &Ty) -> Option<Ty> {
    let Ty::Ref(target) = object else {
      return None;
    };
    if self.scope.heap.is_summary(*target) || self.scope.heap.is_declared(object) {
      return None;
    }
    let Ty::Instance {
      class,
      attrs,
      partial,
      ..
    } = self.scope.heap.contents(*target)
    else {
      return None;
    };
    if self.classes[class].reads_hooked {
      return None;
    }
    if partial {
      let mut values: Vec<Ty> = attrs.values().cloned().collect();
      values.push(Ty::External);
      return Some(self.scope.heap.alloc_private(Ty::dict(
        Ty::Str(None),
        super::collections::element_of(values),
      )));
    }
    let entries = attrs
      .into_inner()
      .into_iter()
      .map(|(name, value)| {
        // Set on some path only: there, or not.
        let entry = match value.without_absent() {
          Some(value) => Entry {
            value,
            present: false,
          },
          None => Entry {
            value,
            present: true,
          },
        };
        (crate::ty::Key::Str(name.into()), entry)
      })
      .collect();
    Some(self.scope.heap.alloc_private(Ty::dict_of(entries)))
  }

  /// `del object.attr`. On an object of a class of the project that runs nothing else when
  /// an attribute is deleted, a property's deleter is called, and an attribute of the
  /// object's own is gone. Anything else is handed to code that is not followed, as it was.
  pub(super) fn delete_attribute(&mut self, object: ExprId, object_ty: &Ty, attr: &str) {
    self.delete_attribute_as(Some(object), object_ty, attr, false);
  }

  /// `del object.attr`, or, with `past_delattr`, `object.__delattr__(object, attr)`, which
  /// deletes as the default does whatever `__delattr__` the class has. `object` is the
  /// expression deleted through, where there is one.
  pub(super) fn delete_attribute_as(&mut self, object: Option<ExprId>, object_ty: &Ty, attr: &str, past_delattr: bool) {
    self.note_assigned_on(object_ty, attr);
    // Any of a group of alternatives: on each path, exactly that one.
    if let Ty::Union(members) = object_ty
      && self.scope.heap.alternatives_of(members).is_some()
    {
      for member in members {
        self.delete_attribute_as(object, member, attr, past_delattr);
      }
      return;
    }
    // One of several, and code of the project's takes the deletion from one of them: each is
    // deleted from on a path of its own.
    if let Ty::Union(members) = object_ty
      && members.iter().any(|member| !self.delete_hooks(member, attr).is_empty())
    {
      let returned = self.on_path_of_each(members.to_vec(), |this, member| {
        match this.delete_hooks(member, attr).is_empty() {
          true => this.escape(member),
          false => this.delete_attribute_as(object, member, attr, past_delattr),
        }
        Ty::None
      });
      self.stop_unless_returned(&returned);
      return;
    }
    // What is set on a function is taken out of its `__dict__`.
    if let Ty::Function { dict: Some(dict), .. } = object_ty
      && !super::FUNCTION_SLOTS.contains(&attr)
    {
      self.delete_item_from(&Ty::Ref(*dict), Ty::Str(Some(attr.into())));
      return;
    }
    // A `__delattr__` of the project's takes every deletion (3.3.2): called with the object
    // and the name.
    if !past_delattr
      && let Some(class) = object_ty.instance_class()
      && !self.scope.heap.is_declared(object_ty)
      && let Some(hook) = self.project_hook(class, "__delattr__")
    {
      match hook {
        Some(hook) => {
          let args = vec![object_ty.clone(), Ty::Str(Some(attr.into()))];
          self.call_write_hook(object, object_ty, hook, args);
        }
        None => match object {
          Some(object) => {
            self.escape_expr(object, object_ty);
            self.note_alias(object);
          }
          None => self.escape(object_ty),
        },
      }
      return;
    }
    if let Ty::Ref(target) = object_ty
      && !self.scope.heap.is_summary(*target)
      && !self.scope.heap.is_declared(object_ty)
      && let Ty::Instance {
        class,
        name,
        mut attrs,
        partial,
      } = self.scope.heap.contents(*target)
      && (past_delattr || !self.classes[class].writes_hooked)
      && !self.is_opaque(class)
    {
      match self.class_attribute(class, attr).cloned() {
        Some(Ty::Descriptor(DescriptorKind::Property(_, Accessor::Missing), _))
          if self.reads_plainly(class)
            && let Some(object) = object =>
        {
          self.report_no_accessor(object, object_ty, attr, "deleter");
          return;
        }
        Some(Ty::Descriptor(DescriptorKind::Property(..), _)) if let Some(object) = object => {
          if let Some(deleter) = self.property_deleter(class, attr) {
            let span = self.module.span(object);
            if self.following.depth > 0 {
              match self.call_value(deleter, vec![object_ty.clone()]) {
                Some(returned) => self.stop_unless_returned(&returned),
                None => {
                  self.run_unseen(deleter);
                  self.escape_expr(object, object_ty);
                }
              }
            } else {
              let (followed, failures, may_fail) =
                self.as_outermost_call(|this| this.call_value(deleter, vec![object_ty.clone()]));
              self.report_followed(
                span,
                failures,
                may_fail,
                &Followed {
                  fails: "deleting the attribute fails",
                  may_fail: "deleting the attribute may fail",
                  how: "following the property's deleter",
                },
              );
              match followed {
                Some(returned) => self.stop_unless_returned(&returned),
                None => {
                  self.run_unseen(deleter);
                  self.escape_expr(object, object_ty);
                }
              }
            }
            return;
          }
        }
        // Nothing the class has runs: the object's own attribute goes, if it has one, and what
        // the class has shows through again. Only a data descriptor, with `__set__` or
        // `__delete__`, takes a deletion (3.3.2.2): one with only `__get__` (a cached property)
        // does not.
        found @ (None | Some(Ty::Function { .. } | Ty::Class { .. } | _))
          if !partial && found.as_ref().is_none_or(|found| {
            matches!(found, Ty::Function { .. } | Ty::Class { .. })
              || super::plain_value(found)
              || self.certainly_not_data_descriptor_object(found)
          }) =>
        {
          if attrs.shift_remove(attr).is_some() {
            self.scope.heap.store(
              *target,
              Ty::Instance {
                class,
                name,
                attrs,
                partial,
              },
            );
          }
          return;
        }
        // A descriptor of the project's with a `__delete__`: called with the object (3.3.2.2).
        Some(descriptor @ Ty::Ref(_)) => {
          if let Some(Ty::Function { id, .. }) = descriptor
            .instance_class()
            .and_then(|kind| self.class_attribute(kind, "__delete__"))
            .cloned()
            && let Some(returned) = self.call_value(id, vec![descriptor, object_ty.clone()])
          {
            self.stop_unless_returned(&returned);
            return;
          }
        }
        _ => {}
      }
    }
    let hooks = self.delete_hooks(object_ty, attr);
    if !hooks.is_empty() {
      for hook in hooks {
        self.run_unseen(hook);
      }
      // Each is given the descriptor it is of, and may change it.
      let held = self.class_of(object_ty).map(|class| self.held_on_each_path(class, attr));
      for descriptor in held.into_iter().flatten().filter(|held| held.instance_class().is_some()) {
        self.escape(&descriptor);
      }
    }
    match object {
      Some(object) => {
        self.escape_expr(object, object_ty);
        self.note_alias(object);
      }
      None => self.escape(object_ty),
    }
  }

  /// The functions of the project's that may run where `object.attr` is deleted (3.3.2): the
  /// `__delattr__` of its class, and the `__delete__` of a descriptor, or the deleter of a
  /// property, that the class may hold under the name.
  fn delete_hooks(&self, object: &Ty, attr: &str) -> Vec<usize> {
    let Some(class) = self.class_of(object) else {
      return Vec::new();
    };
    let mut hooks: Vec<usize> = self.project_hook(class, "__delattr__").flatten().into_iter().collect();
    for held in self.held_on_each_path(class, attr) {
      match &held {
        Ty::Descriptor(DescriptorKind::Property(_, deleter), _) => hooks.extend(deleter.function()),
        held => {
          if let Some(kind) = held.instance_class()
            && let Some(Ty::Function { id, .. }) = self.class_attribute(kind, "__delete__")
          {
            hooks.push(*id);
          }
        }
      }
    }
    hooks
  }

  /// The function that `@attr.deleter` gave the property `attr` of class `class`, or a class
  /// it inherits from.
  fn property_deleter(&self, class: usize, attr: &str) -> Option<usize> {
    match self.class_attribute(class, attr)? {
      Ty::Descriptor(DescriptorKind::Property(_, deleter), _) => deleter.function(),
      _ => None,
    }
  }

  /// Whether `expr` names builtin `name`: nothing in the module rebinds it.
  pub(super) fn names_builtin(&self, expr: ExprId, name: &str) -> bool {
    matches!(&self.module.exprs[expr], Expr::Name(written) if written == name)
      && self.scope.lookup(name).is_none()
      && !self.module.bound_names.iter().any(|bound| bound == name)
  }
}

impl TyCheck<'_> {
  /// What Python puts in the namespace the class statement of `class` hands its metaclass,
  /// besides what the body binds and its docstring, by name: what, and whether it is always
  /// there. `__module__` is the module's `__name__` (3.3.3.6). Python 3 puts in `__qualname__`
  /// too, which Python 2 does not; those that only some versions put in (`__firstlineno__` and
  /// `__static_attributes__` from 3.13), or only with what the body has (`__annotations__`,
  /// `__classcell__` for a `super()`), are left out, so that a metaclass that goes through the
  /// namespace can be followed key by key.
  fn namespace_implicit(&self, class: usize) -> [(&'static str, Ty, bool); 2] {
    [
      ("__module__", self.classes[class].dunder_module.clone(), true),
      ("__qualname__", Ty::Str(None), true),
    ]
  }
}

/// Of what type something Python puts in a class's namespace is.
#[derive(Clone, Copy)]
enum Implicit {
  Str,
  None,
}

impl Implicit {
  fn ty(self) -> Ty {
    match self {
      Implicit::Str => Ty::Str(None),
      Implicit::None => Ty::None,
    }
  }
}

/// Adds to `entries` each of `implicit` they do not already have.
fn add_implicit(entries: &mut crate::ty::Entries, implicit: &[(&str, Ty, bool)]) {
  for (name, value, present) in implicit {
    let key = crate::ty::Key::Str((*name).to_string().into());
    if !entries.contains_key(&key) {
      let entry = Entry {
        value: value.clone(),
        present: *present,
      };
      entries.insert(key, entry);
    }
  }
}

/// Whether `name` is a special method's (`__len__`): one Python calls for an operation, not
/// only when it is called by name.
fn is_special(name: &str) -> bool {
  name.len() > 4 && name.starts_with("__") && name.ends_with("__")
}

/// The metaclass a class statement picks, and what `type(x)` gives (3.3.3.3).
impl<'m> TyCheck<'m> {
  /// The builtin `type`, as a value.
  pub(super) fn builtin_type(&self) -> Option<Ty> {
    self
      .stdlib
      .class_named("builtins", "type")
      .map(|item| self.stdlib.value(item))
  }

  /// Whether `value` is the builtin class `type`.
  pub(super) fn is_builtin_type(&self, value: &Ty) -> bool {
    matches!(value, Ty::Stub(stub) if &*stub.name == "builtins.type")
  }

  /// The metaclass of the class value `class`, as Python picked it where the class was made: a
  /// class of the project, or of the standard library (`type` included).
  fn metaclass_of_class(&self, class: &Ty) -> Option<Ty> {
    match class {
      Ty::Class { id, .. } => self.classes[*id].made_by.clone(),
      Ty::Stub(stub) => match self.stdlib.metaclass_of(stub.id)? {
        Some(named) => Some(named),
        None => self.builtin_type(),
      },
      _ => None,
    }
  }

  /// The metaclass the statement `def` picks (3.3.3.3), its bases, `written` so, and keywords
  /// having been worked out to `bases` and `keywords`: the one `metaclass=` names, or else the most
  /// derived of its bases' metaclasses; `type` where there is none. `None` where that is not
  /// known: a base or the metaclass is not, a keyword other than `metaclass`, `*bases`, a
  /// `__metaclass__` in the body (which picks it on Python 2), metaclasses neither of which
  /// derives from the other (the statement raises `TypeError`), or a class with no base on
  /// Python 2, where it is a class of the old kind.
  pub(super) fn metaclass_picked(
    &self,
    def: &hir::ClassDef,
    written: &[ExprId],
    bases: &[Ty],
    keywords: &[Ty],
  ) -> Option<Ty> {
    if def.has_unknown_bases && (!def.metaclass_only || keywords.is_empty()) {
      return None;
    }
    if bases.is_empty() && keywords.is_empty() {
      let span = def.name_span;
      let python2 = self
        .module
        .names
        .py2_only
        .iter()
        .any(|range| range.contains_range(span));
      return if python2 { None } else { self.builtin_type() };
    }
    let mut candidates = Vec::new();
    for keyword in keywords {
      match keyword {
        Ty::Class { .. } => candidates.push(keyword.clone()),
        Ty::Stub(stub) if matches!(&*self.stdlib.get(stub.id), crate::stubs::StubItem::Class { .. }) => {
          candidates.push(keyword.clone());
        }
        _ => return None,
      }
    }
    for (base, written) in bases.iter().zip(written) {
      let metaclass = match base {
        // `object`, made by `type`.
        _ if self.names_builtin(*written, "object") => self.builtin_type()?,
        Ty::Class { .. } | Ty::Stub(_) => self.metaclass_of_class(base)?,
        _ => return None,
      };
      candidates.push(metaclass);
    }
    self.most_derived(&candidates)
  }

  /// Of the metaclasses `candidates`, the one that derives from each of the others.
  fn most_derived(&self, candidates: &[Ty]) -> Option<Ty> {
    candidates
      .iter()
      .find(|candidate| {
        candidates
          .iter()
          .all(|other| self.derives_from(candidate, other))
      })
      .cloned()
  }

  /// Whether metaclass `sub` is metaclass `base` or derives from it, as far as that is known.
  fn derives_from(&self, sub: &Ty, base: &Ty) -> bool {
    if sub == base {
      return true;
    }
    match (sub, base) {
      // Every metaclass derives from `type`.
      (_, base) if self.is_builtin_type(base) => true,
      (Ty::Class { id: sub, .. }, Ty::Class { id: base, .. }) => {
        self.classes[*sub].mro.contains(base)
      }
      (Ty::Stub(sub), Ty::Stub(base)) => self.stdlib.inherits(sub.id, base.id),
      _ => false,
    }
  }

  /// What `type(x)` gives, `x.__class__`: for a class, the metaclass that made it; for an object
  /// of the project or a builtin value, its class. `None` where that is not known.
  pub(super) fn class_of_value(&self, value: &Ty) -> Option<Ty> {
    let builtin = |name: &str| {
      self
        .stdlib
        .class_named("builtins", name)
        .map(|item| self.stdlib.value(item))
    };
    match value {
      Ty::Instance { class, .. } => Some(self.class_as_value(*class)),
      Ty::Class { .. } | Ty::Stub(_) => self.metaclass_of_class(value),
      Ty::Int(_) => builtin("int"),
      Ty::Float(_) => builtin("float"),
      Ty::Bool(_) => builtin("bool"),
      Ty::Str(_) | Ty::StrAround(_) => builtin("str"),
      Ty::Tuple(_) | Ty::TupleOf(_) => builtin("tuple"),
      Ty::List(..) => builtin("list"),
      Ty::Set(kind, ..) => builtin(kind.name()),
      Ty::Dict { .. } => builtin("dict"),
      Ty::Range(_) => builtin("range"),
      Ty::None => self
        .stdlib
        .class_named("types", "NoneType")
        .map(|item| self.stdlib.value(item)),
      // One of several values: the class of one of them.
      Ty::Union(members) => members
        .iter()
        .map(|member| self.class_of_value(&self.load(member)))
        .collect::<Option<Vec<Ty>>>()
        .map(Ty::union),
      _ => None,
    }
  }
}
