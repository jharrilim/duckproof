//! The `class` statement (8.8): what the bases it lists make of the class, what its body defines, and
//! the metaclass that makes it (3.3.3).

use super::*;

/// What a class statement lists as bases, and what those make of the class.
#[derive(Default)]
struct Bases {
  /// Each that is a class of the project, in order.
  ids: Vec<usize>,
  /// Each as it is written: `C`, for `C[int]`.
  written: Vec<ExprId>,
  /// What each is, for the metaclass Python picks.
  values: Vec<Ty>,
  /// The first listed, if it is a class of the project.
  first: Option<usize>,
  /// The statement has more than plain bases, so what is inherited is not known
  /// (`ClassDef::has_unknown_bases`). Not for `metaclass=ABCMeta`.
  unknown: bool,
  /// The class may have attributes that are not known.
  opaque: bool,
  /// One listed is not a class of the project.
  outside: bool,
  /// The same, other than `unittest.TestCase`.
  other_outside: bool,
  /// One is from outside the project, other than `type`.
  foreign: bool,
  /// What counts as an object of the class may be decided by a metaclass's `__instancecheck__`.
  checks_instances: bool,
  /// `unittest.TestCase` is among what it inherits.
  test_case: bool,
  /// `type` is listed: a metaclass.
  is_type: bool,
  /// One is not a class known at all, worked out in the function the class statement is in
  /// (`self.widget`): it may be a class of the project.
  maybe_of_project: bool,
  /// `dict` is listed.
  dict: bool,
  /// One listed so far holds a dict.
  after_dict: bool,
  /// Every base listed after one that holds a dict does too: then no class of the project comes
  /// after `dict` in the order attributes are found in, where what `dict` defines would hide it.
  dict_order_kept: bool,
  /// `classmethod` or `staticmethod`, if one is listed.
  method: Option<DescriptorKind>,
  /// See [`ClassInfo::holds_dict`].
  holds_dict: bool,
  /// See [`ClassInfo::wraps_function`].
  wraps_function: Option<DescriptorKind>,
}

impl Bases {
  /// One listed is from outside the project, and nothing is known of what it brings.
  fn add_from_outside(&mut self) {
    self.foreign = true;
    self.outside = true;
    self.other_outside = true;
  }
}

impl<'m> TyCheck<'m> {
  /// A `class` statement: its decorators, bases and keywords evaluated in that order, its body run,
  /// the class made by its metaclass, and the name bound.
  pub(super) fn infer_class_def(&mut self, def: &'m hir::ClassDef) -> Flow {
    let decorators = self.evaluate_decorators(&def.decorators);
    if self.raising.stopped.is_some() {
      return Flow::Exit;
    }
    let mut bases = self.listed_bases(def);
    let (metaclass, keyword_values) = self.class_keywords(def);
    // Registered before its body is inferred, so its methods know which class they are in.
    let (id, unordered) = self.register_class(def, &mut bases, metaclass, &keyword_values);
    // The body raised: so does the statement, which makes no class (8.8).
    if self.class_body(def, id) == Flow::Exit {
      return Flow::Exit;
    }
    if let Some(Ty::Function { id: finalizer, .. }) = self.classes[id].attrs.get("__del__") {
      self.collected.finalizers.push(*finalizer);
    }
    let made = self.call_metaclass(def, id, &bases);
    // The metaclass raised: so does the statement, which binds nothing (8.8).
    if made == metaclass::Made::Raised {
      self.raise_here();
      return Flow::Exit;
    }
    self.set_names(id);
    self.class_hooks(id);
    if made == metaclass::Made::Made {
      let opaque =
        bases.outside || unordered || bases.ids.iter().any(|base| self.classes[*base].opaque);
      self.made_class(id, opaque, bases.checks_instances);
    } else {
      self.made_by_one_of_several(def, id, &bases, made);
    }
    self.bind_decorated(
      &def.name,
      Ty::Class {
        id,
        name: def.name.clone().into(),
      },
      decorators,
      None,
    );
    Flow::Next
  }

  /// The bases a class statement lists, evaluated where it is, and what they make of the class.
  fn listed_bases(&mut self, def: &'m hir::ClassDef) -> Bases {
    // `metaclass=ABCMeta` is what inheriting from `ABC` comes to: calling the class makes an
    // object of it, and the metaclass changes nothing its body defines.
    let abstract_keyword = def.metaclass_only
      && matches!(def.keywords.as_slice(), [keyword]
        if matches!(self.peek_class(*keyword), Some(Ty::Stub(stub)) if &*stub.name == "abc.ABCMeta"));
    let unknown = def.has_unknown_bases && !abstract_keyword;
    let plain = def.keywords.is_empty() && !unknown;
    let mut bases = Bases {
      unknown,
      opaque: def.has_unknown_bases,
      other_outside: def.has_unknown_bases,
      foreign: unknown && !def.metaclass_only,
      dict_order_kept: true,
      ..Bases::default()
    };
    for (position, listed) in def.bases.iter().enumerate() {
      self.class_base(&mut bases, position, *listed);
      if plain && let Some(value) = bases.values.last().cloned() {
        self.base_is_no_class(*listed, &value);
      }
    }
    self.builtin_kinds_inherited(&mut bases);
    bases
  }

  /// Adds the base `listed`, the one at `position`, to `bases`.
  fn class_base(&mut self, bases: &mut Bases, position: usize, listed: ExprId) {
    let (base, base_value) = match self.subscripted_class(listed) {
      Some(class) => class,
      None => (listed, self.infer_expr(listed)),
    };
    bases.written.push(base);
    bases.values.push(base_value.clone());
    match base_value {
      Ty::Class { id, .. } => {
        if position == 0 {
          bases.first = Some(id);
        }
        // After `dict` in the order attributes are found in, unless it holds one too.
        match self.classes[id].holds_dict {
          true => bases.after_dict = true,
          false => bases.dict_order_kept &= !bases.after_dict,
        }
        bases.test_case |= self.classes[id].test_case.is_some();
        bases.ids.push(id);
      }
      Ty::Stub(stub) if self.library_base(&stub.name) == Some(library::Base::TestCase) => {
        bases.test_case = true;
        bases.opaque = true;
        bases.outside = true;
        bases.foreign = true;
        bases.checks_instances |= !self.names_builtin_class(base);
      }
      // An object of a thread's own: as any other, on the thread that uses it. The class
      // is held as a class of the project with nothing in it (see `library::threading`).
      Ty::Stub(stub) if self.library_base(&stub.name) == Some(library::Base::ThreadLocal) => {
        let id = self.library_class(&stub);
        if position == 0 {
          bases.first = Some(id);
        }
        bases.dict_order_kept &= !bases.after_dict;
        bases.ids.push(id);
      }
      // Nor does `Generic` add anything but `__dunder__` names.
      Ty::Stub(stub) if self.library_base(&stub.name) == Some(library::Base::Generic) => {}
      // `abc.ABC` is `class ABC(metaclass=ABCMeta): __slots__ = ()`. What it brings is its
      // metaclass, which answers what the class does not have (`register`), and whose
      // `__subclasscheck__` decides what counts as one (3.3.4): as any base from outside.
      // But it gives the class's objects nothing, so what the class defines is what they
      // have: a method of it is the one called on an object declared to be of it.
      Ty::Stub(stub) if &*stub.name == "abc.ABC" => {
        bases.opaque = true;
        bases.foreign = true;
        bases.other_outside = true;
        bases.checks_instances = true;
      }
      // Every class inherits from `object`; naming it adds nothing.
      _ if matches!(&self.module.exprs[base], Expr::Name(name) if name == "object" && self.scope.lookup(name).is_none()) =>
        {}
      // `type`, however the value was worked out (`type(unittest.TestCase)`, a name it
      // was bound to): a metaclass.
      ref value if self.names_builtin(base, "type") || self.is_builtin_type(value) => {
        bases.is_type = true;
        bases.opaque = true;
        bases.outside = true;
        bases.other_outside = true;
      }
      // `dict` changes nothing its body writes, and its objects are dicts: what they hold
      // as one is followed (see `ClassInfo::holds_dict`).
      _ if self.names_builtin(base, "dict") => {
        bases.dict = true;
        bases.after_dict = true;
        bases.opaque = true;
      }
      // `classmethod` and `staticmethod` change nothing the body writes; their objects
      // bind the function they hold when read (see `ClassInfo::wraps_function`).
      _ if self.names_builtin(base, "classmethod") || self.names_builtin(base, "staticmethod") => {
        let kind = match self.names_builtin(base, "classmethod") {
          true => DescriptorKind::Class,
          false => DescriptorKind::Static,
        };
        if bases.method.is_some_and(|other| other != kind) {
          bases.add_from_outside();
        }
        bases.method = Some(kind);
        bases.opaque = true;
      }
      other => {
        bases.maybe_of_project |= !matches!(other, Ty::Stub(_)) && self.base_worked_out_here(base);
        bases.foreign = true;
        bases.opaque = true;
        bases.outside = true;
        bases.other_outside = true;
        bases.checks_instances |= !self.names_builtin_class(base);
      }
    }
  }

  /// Whether objects of the class are dicts whose entries are followed, or bind a function as
  /// `classmethod` and `staticmethod` do: only when nothing else outside the project is among what
  /// it inherits.
  fn builtin_kinds_inherited(&self, bases: &mut Bases) {
    let dict_inherited = bases.dict || bases.ids.iter().any(|base| self.classes[*base].holds_dict);
    bases.holds_dict = dict_inherited
      && bases.dict_order_kept
      && !bases.other_outside
      && !bases.foreign
      && !bases.ids
        .iter()
        .any(|base| self.classes[*base].outside || self.classes[*base].reads_hooked);
    // Otherwise `dict` is a base from outside like any other.
    if dict_inherited && !bases.holds_dict {
      bases.add_from_outside();
    }
    // The same for `classmethod` and `staticmethod`, with nothing else outside the project,
    // nor `dict`, nor the other of them inherited.
    let inherited_kinds: Vec<DescriptorKind> =
      bases.ids.iter().filter_map(|base| self.classes[*base].wraps_function).collect();
    let method_kind = bases.method.or_else(|| inherited_kinds.first().copied());
    bases.wraps_function = method_kind.filter(|kind| {
      !dict_inherited
        && !bases.other_outside
        && !bases.foreign
        && inherited_kinds.iter().all(|other| other == kind)
        && !bases.ids
          .iter()
          .any(|base| self.classes[*base].outside || self.classes[*base].reads_hooked)
    });
    if method_kind.is_some() && bases.wraps_function.is_none() {
      bases.add_from_outside();
    }
  }

  /// The keywords of a class statement evaluated: the metaclass of the project among them, if any,
  /// and what each is. What a keyword is given (a metaclass, usually) gets the class to do as it
  /// likes with, unless it is a metaclass of the project, which is followed as it makes the class.
  fn class_keywords(&mut self, def: &'m hir::ClassDef) -> (Option<usize>, Vec<Ty>) {
    let mut metaclass = None;
    let mut keyword_values = Vec::new();
    for keyword in &def.keywords {
      let given = self.infer_expr(*keyword);
      keyword_values.push(given.clone());
      if def.metaclass_only
        && let Ty::Class { id, .. } = &given
      {
        metaclass = Some(*id);
        if self.classes[*id].metatype {
          continue;
        }
      }
      self.escape_expr(*keyword, &given);
    }
    (metaclass, keyword_values)
  }

  /// Adds the class a statement makes to those known, as it is before its body has run: which it is,
  /// and whether Python would reject the order of its bases.
  fn register_class(
    &mut self,
    def: &'m hir::ClassDef,
    bases: &mut Bases,
    metaclass: Option<usize>,
    keyword_values: &[Ty],
  ) -> (usize, bool) {
    let listed_known = (!bases.unknown || def.metaclass_only)
      && bases.written.iter().zip(&bases.values).all(|(base, value)| {
        matches!(value, Ty::Class { .. })
          || matches!(&self.module.exprs[*base], Expr::Name(name) if name == "object" && self.scope.lookup(name).is_none())
      });
    let metatype = !bases.foreign
      && (bases.is_type || bases.ids.iter().any(|base| self.classes[*base].metatype))
      && bases.ids
        .iter()
        .all(|base| !self.classes[*base].outside || self.classes[*base].metatype);
    let made_by = self.metaclass_picked(def, &bases.written, &bases.values, keyword_values);
    let site = (std::ptr::from_ref(def) as usize, self.scope.home_activation());
    let id = *self.defined.classes.entry(site).or_insert(self.classes.len());
    bases.opaque |= bases.ids.iter().any(|base| self.classes[*base].opaque);
    bases.checks_instances |= bases
      .ids
      .iter()
      .any(|base| self.classes[*base].checks_instances);
    // A `metaclass=` that is followed is no base (3.3.3.1): the class has those listed.
    let keyword_followed =
      def.metaclass_only && metaclass.is_some_and(|meta| self.classes[meta].metatype);
    let outside = (def.has_unknown_bases && !keyword_followed)
      || bases.outside
      || bases.ids.iter().any(|base| self.classes[*base].outside);
    // Nor is one of the standard library, which adds none (`ABCMeta`).
    let keyword_known = keyword_followed || def.metaclass_only && matches!(keyword_values, [Ty::Stub(_)]);
    let library_bases: Option<Vec<u32>> = match def.keywords.is_empty() && !bases.unknown || keyword_known {
      true => bases.values
        .iter()
        .filter_map(|base| match base {
          Ty::Class { .. } => None,
          Ty::Stub(stub) => Some(Some(stub.id)),
          _ => Some(None),
        })
        .collect(),
      false => None,
    };
    let mut unordered = false;
    let mro = match linearize(id, &bases.ids, &self.classes) {
      Some(mro) => mro,
      // Python would reject the class; we just stop claiming to know what it inherits.
      None => {
        bases.opaque = true;
        unordered = true;
        vec![id]
      }
    };
    // A method that takes nothing cannot be called on an object of the class: what declares one declares
    // an interface, and what calling it gives is up to a base not seen (3.3.3, `__call__` of a metaclass).
    let takes_nothing = |stmt: &hir::Stmt| {
      matches!(stmt, hir::Stmt::FunctionDef(def)
        if def.params.is_empty() && !def.has_varargs && !def.has_kwargs && !def.is_decorated)
    };
    let construction_unknown = bases.unknown
      || (outside && def.body.iter().any(takes_nothing))
      || bases
        .ids
        .iter()
        .any(|base| self.classes[*base].construction_unknown);
    let trusted = if !outside {
      mro.clone()
    } else {
      let mut trusted = vec![id];
      match bases.first {
        // Nothing else is listed, so what it trusts comes next.
        Some(base) if def.bases.len() == 1 => {
          trusted.extend(self.classes[base].trusted.iter().copied());
        }
        Some(base) => trusted.push(base),
        None => {}
      }
      trusted
    };
    let plainly_outside = outside
      && !bases.other_outside
      && def.keywords.is_empty()
      && bases.ids.iter().all(|base| {
        let base = &self.classes[*base];
        !base.outside || base.plainly_outside
      });
    let made = ClassInfo {
      dunder_module: self.dunder_name_here(),
      plainly_outside,
      module: self.current,
      name: def.name.clone(),
      attrs: Default::default(),
      bases: (listed_known && !unordered).then(|| bases.ids.clone()),
      outside,
      trusted,
      replaced: false,
      handed_on: false,
      made_once: self.fn_stack.len() == 1 && self.scope.at_module_level() && self.ways_out.loop_exits.is_empty(),
      declared: IndexMap::default(),
      declared_in_body: Default::default(),
      says_get: false,
      decorated: def.is_decorated,
      dataclass: false,
      docstring: matches!(
        def.body.first(),
        Some(hir::Stmt::Expr(expr)) if matches!(self.module.exprs[*expr], hir::Expr::Str(_))
      ),
      slots: def.slots.clone().unwrap_or_default(),
      slots_unknown: def.slots_unknown,
      changed_in_project: false,
      mro,
      opaque: bases.opaque,
      holds_dict: bases.holds_dict,
      wraps_function: bases.wraps_function,
      library_bases,
      why: None,
      attr_why: HashMap::default(),
      reads_hooked: false,
      getattr_hooked: false,
      writes_hooked: false,
      construction_unknown,
      metaclass: metaclass
        .or_else(|| bases.ids.iter().find_map(|base| self.classes[*base].metaclass)),
      made_by,
      strings: def.strings.clone(),
      plain_values: def.plain_values.clone(),
      volatile: Vec::new(),
      written_in_bodies: Vec::new(),
      metatype,
      set_by_name: false,
      made_by_metaclass: construction_unknown
        && (!bases.unknown || def.metaclass_only)
        && bases.ids.iter().all(|base| {
          let base = &self.classes[*base];
          !base.construction_unknown || base.made_by_metaclass
        }),
      checks_instances: def.has_unknown_bases || bases.checks_instances,
      patches: 0,
      test_case: bases.test_case.then_some((self.current, def.name_span)),
      skipped: false,
      unknown_base: bases.maybe_of_project,
      impure_writes: Vec::new(),
      attrs_given_up: 0,
    };
    match self.classes.get_mut(id) {
      // The same statement run again in the same run: what happened to the class since
      // still happened to it.
      Some(existing) => {
        let existing = std::mem::replace(existing, made);
        let info = &mut self.classes[id];
        info.patches = existing.patches;
        info.replaced = existing.replaced;
        info.handed_on = existing.handed_on;
        info.changed_in_project = existing.changed_in_project;
        info.set_by_name = existing.set_by_name;
        info.volatile = existing.volatile;
        info.written_in_bodies = existing.written_in_bodies;
        info.skipped = existing.skipped;
        info.why = existing.why;
        info.attr_why = existing.attr_why;
        info.impure_writes = existing.impure_writes;
      }
      None => self.classes.push(made),
    }
    (id, unordered)
  }

  /// Runs the body of a class statement, and gives the class what it bound.
  fn class_body(&mut self, def: &'m hir::ClassDef, id: usize) -> Flow {
    self.scope.push(Frame::class(&def.locals));
    self.qualname.push(def.name.clone());
    self.class_stack.push(id);
    let body_flow = self.infer_block(&def.body);
    self.make_dataclass(id, def);
    self.class_stack.pop();
    self.qualname.pop();
    let body = self.scope.pop();
    let maybe_unbound = body.maybe_unbound();
    let attrs = body.vars;
    // A metaclass given the Python 2 way, or a hook for what counts as a subclass.
    if attrs.contains_key("__metaclass__") || attrs.contains_key("__subclasshook__") {
      self.classes[id].checks_instances = true;
    }
    if let Some(Ty::Class { id: metaclass, .. }) = attrs.get("__metaclass__") {
      self.classes[id].metaclass = Some(*metaclass);
    }
    self.classes[id].attrs = attrs
      .into_iter()
      .map(|(name, ty)| {
        // Bound on some of the paths through the body only (8.8, 4.2.1): on the others the
        // class does not have it. Not said of a special method, which what the language
        // calls implicitly is taken to find.
        let ty = match maybe_unbound.contains(&name) && !is_dunder(&name) {
          true => Ty::union([ty, Ty::Absent]),
          false => ty,
        };
        (name.to_string(), ty)
      })
      .collect();
    body_flow
  }

  /// A metaclass of the project makes the class: followed, what it gives the class is known, and the
  /// class is no longer one whose making is not. So too where the only base from outside the project
  /// is `unittest.TestCase`, which is handed to it as is.
  fn call_metaclass(&mut self, def: &'m hir::ClassDef, id: usize, bases: &Bases) -> metaclass::Made {
    let plainly = (!def.has_unknown_bases || def.metaclass_only)
      && bases.written.iter().zip(&bases.values).all(|(base, value)| match value {
        Ty::Class { id, .. } => {
          let base = &self.classes[*id];
          !base.outside || base.plainly_outside
        }
        Ty::Stub(stub) => self.library_base(&stub.name) == Some(library::Base::TestCase),
        _ => self.names_builtin(*base, "object"),
      });
    let handed = (bases.foreign && plainly).then(|| {
      let object = self
        .stdlib
        .class_named("builtins", "object")
        .map(|item| self.stdlib.value(item));
      def
        .bases
        .iter()
        .zip(&bases.values)
        .map(|(base, value)| match &object {
          Some(object) if self.names_builtin(*base, "object") => object.clone(),
          _ => value.clone(),
        })
        .collect()
    });
    match !bases.foreign && bases.ids.iter().all(|base| !self.classes[*base].outside)
      || plainly
    {
      true => self.make_class(id, &def.name, def.name_span, &bases.ids, handed, None, true),
      false => metaclass::Made::NotCalled,
    }
  }

  /// A descriptor is told which class it is in and under what name (3.3.2.1), and may do anything
  /// with that: `__set_name__` runs here, without being followed.
  fn set_names(&mut self, id: usize) {
    let hooks: Vec<Ty> = self.classes[id]
      .attrs
      .values()
      .filter_map(|ty| ty.instance_class())
      .filter_map(|class| self.class_attribute(class, "__set_name__").cloned())
      .collect();
    for hook in hooks {
      self.classes[id].opaque = true;
      self.classes[id].changed_in_project = true;
      self.classes[id].replaced = true;
      crate::heap::giving_up_for("an attribute's `__set_name__` ran on it, which is not followed", || {
        self.note_class_given_up(id)
      });
      if let Ty::Function { id: hook, .. } = hook {
        self.run_unseen(hook);
      }
    }
  }

  /// Hooks the class defines or inherits that change what attribute access and construction do. A
  /// base handed to code that is not followed is taken as written: that code rarely gives it hooks,
  /// and a subclass made after it is no different from one made before.
  fn class_hooks(&mut self, id: usize) {
    let defines =
      |this: &Self, hook: &str| this.class_attribute_through(id, hook, true).is_some();
    let reads_hooked = defines(self, "__getattribute__");
    // A `__setattr__` or `__delattr__` of the project's is followed where an attribute is
    // assigned or deleted; only one that is not makes writes unknown.
    let unfollowed = |this: &Self, hook: &str| {
      matches!(this.class_attribute_through(id, hook, true), Some(found) if !matches!(found, Ty::Function { .. }))
    };
    let writes_hooked = unfollowed(self, "__setattr__") || unfollowed(self, "__delattr__");
    // `__init_subclass__` of a base runs for this class and may give it anything.
    let subclass_hook = self.classes[id].mro[1..]
      .iter()
      .any(|base| self.classes[*base].attrs.contains_key("__init_subclass__"));
    let hooks: Vec<usize> = self.classes[id].mro[1..]
      .iter()
      .filter_map(
        |base| match self.classes[*base].attrs.get("__init_subclass__") {
          Some(Ty::Function { id, .. }) => Some(*id),
          _ => None,
        },
      )
      .collect();
    for hook in hooks {
      self.run_unseen(hook);
    }
    let info = &mut self.classes[id];
    info.reads_hooked = reads_hooked;
    info.writes_hooked = writes_hooked;
    info.opaque |= reads_hooked || subclass_hook;
    if defines(self, "__getattr__") {
      self.classes[id].getattr_hooked = true;
    }
    if defines(self, "__new__") {
      self.classes[id].construction_unknown = true;
      self.classes[id].made_by_metaclass = false;
    }
  }

  /// The class was not made by a metaclass that is followed. A base that may be one of several
  /// classes of the project has the metaclass of the one it is (3.3.3.3): each such metaclass may be
  /// the one called, and so may the one the other bases give, rather than one of those derived from
  /// it.
  fn made_by_one_of_several(
    &mut self,
    def: &'m hir::ClassDef,
    id: usize,
    bases: &Bases,
    made: metaclass::Made,
  ) {
    let mut metaclasses: Vec<usize> = bases.values
      .iter()
      .filter_map(|value| match value {
        Ty::Union(members) => Some(members),
        _ => None,
      })
      .flatten()
      .filter_map(|member| match member {
        Ty::Class { id: base, .. } => self.classes[*base].metaclass,
        _ => None,
      })
      .filter(|metaclass| Some(*metaclass) != self.classes[id].metaclass)
      .collect();
    metaclasses.sort_unstable();
    metaclasses.dedup();
    let certain = metaclasses.is_empty();
    if !certain && made == metaclass::Made::NotCalled {
      metaclasses.extend(self.classes[id].metaclass);
    }

    let called = made != metaclass::Made::NotCalled || !certain;
    self.unmade_class(id, bases.first, def.bases.len(), called, None, def.name_span);
    for metaclass in metaclasses {
      self.on_some_paths(|this| this.metaclass_called_for_unknown(metaclass, id, None, def.name_span));
    }
  }
}
