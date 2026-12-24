//! What each builtin the checker understands gives, one by one. Which of them a call is of is in
//! `infer_builtin_call`.

use super::*;

impl<'m> TyCheck<'m> {
  /// `reveal_type(expr)` reports the inferred type, as in other Python type checkers.
  pub(super) fn reveal_type(&mut self, arg: ExprId) -> Option<Ty> {
    let module = self.module;
    let ty = self.infer_expr(arg);
    let mut revealed = Diagnostic::new(
      Rule::RevealType,
      format!("revealed type: `{}`", self.show(&ty)),
      module.span(arg),
    );
    if self.scope.heap.kept_after_handed_on(&ty) {
      revealed = revealed.with_note(crate::infer::KEPT_REVEAL_NOTE);
    } else if self.scope.heap.rests_on_declared(&ty) {
      let note = match self.held_made.get() {
        _ if self.held_unseen.get() => UNSEEN_REVEAL_NOTE,
        true => GIVEN_REVEAL_NOTE,
        false => DECLARED_NOTE,
      };
      revealed = revealed.with_note(note);
    }
    if crate::heap::explaining() {
      if self.show(&ty).to_string().contains("Unknown") {
        revealed = self.explain_class_read(revealed, arg);
      }
      if let Expr::Name(name) = &module.exprs[arg]
        && self.show(&ty).to_string().contains("Unknown")
        && let Some((span, said)) = self.value_origin_of(name)
      {
        revealed = revealed.with_label(span, format!("why: given here {said}"));
      }
      if self.show(&ty).to_string().contains("Unknown") {
        revealed = self.explain_module_variable(revealed, arg);
      }
      revealed = self.explain_given_up(revealed, &ty);
    }
    self.report(revealed);
    Some(ty)
  }

  /// `delattr(object, name)` is `del object.<name>` for whatever string `name` holds (Library
  /// Reference, `delattr`): the name written out, or worked out. Under one of several names known,
  /// that one is deleted, on a path of its own. Under a name not known, the object is handed on.
  pub(super) fn call_delattr(&mut self, object: ExprId, attr: ExprId) -> Option<Ty> {
    let object_ty = self.infer_expr(object);
    let names = match self.name_written(attr) {
      Some(name) => Some(vec![name]),
      None => literal_strs(&self.infer_expr(attr)),
    };
    match names.as_deref() {
      Some([name]) => self.delete_attribute(object, &object_ty, name),
      Some(names) => {
        let each: Vec<Ty> = names.iter().map(|name| Ty::Str(Some(name.clone().into()))).collect();
        self.on_each_member(&each, |this, name| {
          if let Ty::Str(Some(name)) = name {
            this.delete_attribute(object, &object_ty, name);
          }
        });
      }
      None => {
        self.escape_expr(object, &object_ty);
        return Some(Ty::External);
      }
    }
    Some(Ty::None)
  }

  /// `any(test(item) for item in items)`: gone through now, until an item decides (see
  /// `stops_when`). Known when the items are, one by one, and each that was reached is known to be
  /// truthy or not.
  pub(super) fn any_or_all(&mut self, any: bool, iterable: ExprId) -> Option<Ty> {
    let known = match self.infer_expr(iterable) {
      Ty::Tuple(items) => {
        let mut known = Some(!any);
        for item in &items {
          match self.truthiness_of(item) {
            Some(truth) if truth == any => {
              known = Some(any);
              break;
            }
            Some(_) => {}
            None => {
              known = None;
              break;
            }
          }
        }
        known
      }
      _ => None,
    };
    Some(Ty::Bool(known))
  }

  /// `hasattr(obj, name)` is `getattr(obj, name)` that does not raise `AttributeError` (Library
  /// Reference, `hasattr`): the name may be any string, written out or not. Each it may be is asked;
  /// the answer is known where every one gives the same.
  pub(super) fn call_hasattr(&mut self, object: ExprId, attr: ExprId) -> Option<Ty> {
    let module = self.module;
    let object_ty = self.infer_expr(object);
    let attr_ty = self.infer_expr(attr);
    let names = match &module.exprs[attr] {
      Expr::Str(attr) => Some(vec![attr.clone()]),
      _ => literal_strs(&attr_ty),
    };
    let mut answers = Vec::new();
    for name in names.iter().flatten() {
      // A module of the project that may answer with its `__getattr__` is asked.
      if let Ty::Module(module_name) = &object_ty
        && let Some(target) = self.index.module(module_name)
      {
        self.ask_module_getattr(target, name);
      }
      // A property is asked by running its getter, which may raise `AttributeError`.
      answers.push(match self.property_getter(&object_ty, name) {
        Some(getter) => {
          self.read_property(&object_ty, name, &getter);
          None
        }
        // So is a descriptor, by calling its `__get__` (3.3.2.2), and each object it may be.
        None if matches!(object_ty, Ty::Union(_)) || self.read_by_get(&object_ty, name) => {
          let read = self.going_on_if_raised(|this| match &object_ty {
            Ty::Union(_) => this.read_from_each(object, &object_ty, name),
            _ => Some(this.follow_read_hook(&object_ty, name, None).unwrap_or(Ty::External)),
          });
          match read {
            Some(_) => None,
            None => self.has_attribute(&object_ty, name),
          }
        }
        None => self.has_attribute(&object_ty, name),
      });
    }
    let known = match answers.split_first() {
      Some((first, rest)) if rest.iter().all(|answer| answer == first) => *first,
      _ => None,
    };
    // Asking is reading: it runs the hooks a read would.
    self.used_through(&object_ty, &["__getattr__", "__getattribute__"]);
    Some(Ty::Bool(known))
  }

  /// `dir(cls)` or `dir(obj)`, for a class of the project whose names are all known, or an object of
  /// one that holds what it is known to: the names, sorted, with those every class has from
  /// `object`, which are not listed; so not known one by one.
  pub(super) fn call_dir(&mut self, object: ExprId) -> Option<Ty> {
    let object_ty = self.infer_expr(object);
    let names = match self.load(&object_ty) {
      Ty::Class { id, .. } => self.class_names(id),
      Ty::Instance {
        class,
        attrs,
        partial: false,
        ..
      } if !self.scope.heap.is_declared(&object_ty) => self.class_names(class).map(|mut names| {
        names.extend(attrs.keys().cloned());
        names
      }),
      _ => None,
    };
    let Some(names) = names else {
      self.escape_expr(object, &object_ty);
      return Some(self.alloc(Ty::List(Box::new(Ty::Str(None)), None)));
    };
    let mut element: Vec<Ty> = names
      .into_iter()
      .map(|name| Ty::Str(Some(name.into())))
      .collect();
    element.push(Ty::Str(None));
    Some(self.alloc(Ty::List(Box::new(Ty::union(element)), None)))
  }

  /// `isinstance(object, class)` (Library Reference, `isinstance`).
  pub(super) fn call_isinstance(&mut self, object: ExprId, class: ExprId) -> Option<Ty> {
    let object_ty = self.infer_expr(object);
    let class_ty = self.infer_expr(class);
    if let Some(known) = self.checked_by_hook(&object_ty, class, &class_ty, "__instancecheck__") {
      return Some(Ty::Bool(known));
    }
    // What a declared object is an instance of is taken on trust, not known.
    let known = if self.scope.heap.is_declared(&object_ty) {
      None
    } else {
      self.instance_of(&object_ty, class, &class_ty)
    };
    // Or by what earlier tests found of the object the name holds.
    let known = known.or_else(|| match &self.module.exprs[object] {
      Expr::Name(name) => self.instance_of_by_tests(name, &class_ty),
      _ => None,
    });
    Some(Ty::Bool(known))
  }

  /// `type(name, bases, namespace)` with bases or a namespace that are not followed.
  pub(super) fn type_not_followed(&mut self, args: &[ExprId], name: ExprId) -> Option<Ty> {
    let mut given = Vec::new();
    for arg in args {
      let ty = self.infer_expr(*arg);
      given.push(ty.clone());
      match &ty {
        Ty::Tuple(bases) => {
          for base in bases {
            self.escape(base);
            // Its subclass has what the namespace holds: not a rare change.
            if let Ty::Class { id, .. } = base {
              self.classes[*id].replaced = true;
              let id = *id;
              crate::heap::giving_up_for("subclassed by `type(...)` with a namespace not followed", || {
                self.note_class_given_up(id)
              });
            }
          }
        }
        other => self.escape(other),
      }
    }
    // A class all the same, one that inherits from something not known, as a class
    // statement with such a base makes.
    Some(self.opaque_type(name, &given[0], &given[2]))
  }

  /// `getattr(object, name)`, the name worked out (`self._meta.primary_key.safe_name`): what the
  /// object holds under each name it may be, when those are known strings. A class or a module of
  /// the project, under a name not known: some attribute of it. Anything else is not followed.
  pub(super) fn getattr_worked_out(&mut self, object: ExprId, name: ExprId) -> Option<Ty> {
    let module = self.module;
    let object_ty = self.infer_expr(object);
    let name_ty = self.infer_expr(name);
    if let Some(names) = literal_strs(&name_ty) {
      return Some(self.getattr_each(object, &object_ty, &names, module.span(name)));
    }
    if let Some(any) = self.any_attribute(&object_ty) {
      return Some(any);
    }
    self.escape(&object_ty);
    self.escape(&name_ty);
    Some(Ty::External)
  }

  /// `getattr(Class, name)` or `getattr(module, name)`, the name not written out: some attribute of
  /// the class or module.
  pub(super) fn getattr_unwritten(&mut self, object: ExprId, name: ExprId) -> Option<Ty> {
    let object_ty = self.infer_expr(object);
    let any = match self.any_attribute(&object_ty) {
      Some(any) => any,
      // Anything else is handed on, with the name.
      None => {
        let name_ty = self.infer_expr(name);
        self.escape(&object_ty);
        self.escape(&name_ty);
        return Some(Ty::External);
      }
    };
    self.infer_expr(name);
    Some(any)
  }

  /// `getattr(object, name, default)`, the name not written out but known to be one of a few strings
  /// (django's `getattr(cls, self.attname, None)`, for each field in turn): each asked as though
  /// written out. Under a name not known, it is not followed.
  pub(super) fn getattr_with_default(
    &mut self,
    object: ExprId,
    attr_expr: ExprId,
    default: ExprId,
  ) -> Option<Ty> {
    let object_ty = self.infer_expr(object);
    let name_ty = self.infer_expr(attr_expr);
    let default_ty = self.infer_expr(default);
    let Some(names) = literal_strs(&name_ty) else {
      // A class or module of the project: some attribute of it, or the default.
      if let Some(any) = self.any_attribute(&object_ty) {
        self.escape(&default_ty);
        return Some(any.join(&default_ty));
      }
      self.escape(&object_ty);
      self.escape(&name_ty);
      self.escape(&default_ty);
      return Some(Ty::External);
    };
    let found: Vec<Ty> = names
      .iter()
      .map(|attr| self.getattr_or(object, &object_ty, attr, &default_ty))
      .collect();
    Some(Ty::union(found))
  }

  /// Numbers: a list of them on Python 2, an object that gives them on Python 3, which is gone
  /// through the same way. Not with something else, which is asked for a number.
  pub(super) fn call_range(&mut self, name: &str, bounds: &[ExprId]) -> Option<Ty> {
    let tys: Vec<Ty> = bounds.iter().map(|bound| self.infer_expr(*bound)).collect();
    if !tys
      .iter()
      .all(|ty| matches!(self.load(ty), Ty::Int(_) | Ty::Bool(_)))
    {
      // An object's `__index__` gives the bound, as for any builtin that keeps nothing.
      for ty in &tys {
        self.touch_dunders(name, ty);
      }
      return Some(Ty::External);
    }
    let python2 = self.on_python2();
    // Bounds written out (or worked out): the numbers it gives are known, unless there are
    // too many to follow one by one.
    let bounds: Option<Vec<i64>> = tys
      .iter()
      .map(|ty| match self.load(ty) {
        Ty::Int(Some(number)) => Some(number),
        Ty::Bool(Some(truth)) => Some(i64::from(truth)),
        _ => None,
      })
      .collect();
    let numbers = bounds.as_deref().and_then(range_numbers);
    Some(match (python2 && name == "range", numbers) {
      (true, Some(numbers)) => {
        let numbers = numbers.into_iter().map(|number| Ty::Int(Some(number)));
        self.alloc(Ty::list_of(numbers.collect()))
      }
      (true, None) => self.alloc(Ty::List(Box::new(Ty::Int(None)), None)),
      (false, Some(numbers)) => Ty::Range(numbers),
      (false, None) => Ty::Iterable(Box::new(Ty::Int(None))),
    })
  }

  /// Builtins whose result holds the elements of their argument: the same objects.
  pub(super) fn list_of(&mut self, name: &str, iterable: ExprId) -> Option<Ty> {
    // `list(name)`, of a tuple or list whose items are known: those, in order.
    let held = self.peek_name(iterable).map(|held| self.load(&held));
    let (elements, count) = self.consume_iterable_counted(iterable);
    let elements = elements.unwrap_or(Ty::Never);
    let items = match (name, held) {
      ("list", Some(Ty::Tuple(items))) => Some(items),
      ("list", Some(Ty::List(_, Some(items)))) => Some(items.into_inner()),
      _ => None,
    };
    Some(self.alloc(match items {
      Some(items) => Ty::list_of(items),
      None if name == "sorted" => sorted_list(elements, count),
      None => Ty::List(Box::new(elements), None),
    }))
  }

  /// `set(iterable)`, `frozenset(iterable)`.
  pub(super) fn set_of(&mut self, iterable: ExprId) -> Option<Ty> {
    let module = self.module;
    // What it is made of, if those are strings written out, or a dict's keys known one by
    // one: those strings exactly.
    let written = match &module.exprs[iterable] {
      Expr::List(items) | Expr::Tuple(items) | Expr::Set(items) => self.strings_written(items),
      _ => None,
    };
    // `set(d)` or `set(d.keys())`, `d` read without running anything.
    let held = match &module.exprs[iterable] {
      Expr::Call {
        callee,
        args,
        keywords,
      } if args.is_empty() && keywords.is_empty() => match &module.exprs[*callee] {
        Expr::Attribute { object, attr } if attr == "keys" => self.peek_name(*object),
        _ => None,
      },
      _ => self.peek_name(iterable),
    };
    let elements = self.consume_iterable(iterable);
    let keys = held.and_then(|held| {
      let dict = self.load(&held);
      let entries = dict.entries()?;
      entries
        .values()
        .all(|entry| entry.present)
        .then(|| Ty::exact_strings(entries.keys().cloned()))
    });
    let elements = written.or(keys).unwrap_or(elements);
    Some(self.alloc(Ty::Set(Box::new(elements))))
  }

  /// `tuple(iterable)` makes a tuple of the iterable's items, in order (Library Reference, `tuple`):
  /// those items, where they are known one by one or by how many there are; none, where it can give
  /// none; otherwise items of the type it gives, how many not known.
  pub(super) fn tuple_of(&mut self, iterable: ExprId) -> Option<Ty> {
    let ty = self.read_only(iterable);
    let held = self.load(&ty);
    let items = match &held {
      Ty::Tuple(items) => Some(items.clone()),
      Ty::List(_, Some(items)) => Some(items.to_vec()),
      Ty::Str(Some(text)) if text.chars().count() <= ty::MAX_ENTRIES => {
        Some(text.chars().map(|char| Ty::Str(Some(char.to_string().into()))).collect())
      }
      held if crate::infer::call::known_empty(held) => Some(Vec::new()),
      _ => None,
    };
    if let Some(items) = items {
      return Some(Ty::Tuple(items));
    }
    let count = self.known_len(&ty);
    let elements = self.elements_consumed(iterable, &ty, held);
    Some(match (elements, count) {
      (Ty::Never, _) => Ty::Tuple(Vec::new()),
      (elements, Some(count)) if count <= ty::MAX_ENTRIES => Ty::Tuple(vec![elements; count]),
      (elements, _) => Ty::TupleOf(Box::new(elements)),
    })
  }

  /// `reversed(iterable)`, `iter(iterable)`.
  pub(super) fn iterator_of(&mut self, name: &str, iterable: ExprId) -> Option<Ty> {
    let ty = self.read_only(iterable);
    let held = self.load(&ty);
    // Of a tuple, the items, last first (Library Reference, `reversed`).
    if name == "reversed"
      && let Ty::Tuple(items) = &held
    {
      self.reversed_items = Some((iterable, items.iter().rev().cloned().collect()));
    }
    // A list, set or dict is read as the iterator is gone through: by then it may hold
    // more (or, for `reversed`, other items in its places).
    if matches!(ty, Ty::Ref(_)) && matches!(held, Ty::List(..) | Ty::Set(..) | Ty::Dict { .. }) {
      return Some(iterator_over(vec![(ty, true)], IterOf::Elements));
    }
    Some(Ty::Iterator(Box::new(self.elements_consumed(iterable, &ty, held))))
  }

  /// `next` asks an iterator for its next item: it need not be iterable itself.
  pub(super) fn call_next(&mut self, iterator: ExprId) -> Option<Ty> {
    let ty = self.infer_expr(iterator);
    Some(match self.call_dunder(&ty, "__next__", Vec::new()) {
      Some(item) => item,
      None => {
        let held = self.load(&ty);
        match held {
          Ty::Instance { .. } => {
            self.escape_expr(iterator, &ty);
            Ty::External
          }
          held => self.elements_consumed(iterator, &ty, held),
        }
      }
    })
  }

  /// `map(function, *iterables)`: the function is called with one element from each iterable.
  pub(super) fn call_map(&mut self, function: ExprId, iterables: &[ExprId]) -> Option<Ty> {
    let function = self.infer_expr(function);
    let elements = iterables
      .iter()
      .map(|iterable| self.consume_iterable(*iterable))
      .collect();
    // The function is called as the result is gone through, if it is: a call that fails,
    // on every path or some, does not fail here.
    self.conditional += 1;
    self.quiet += 1;
    let produced = self.call_with(&function, elements);
    self.quiet -= 1;
    self.conditional -= 1;
    Some(self.list_on_python2(Ty::Iterator(Box::new(produced))))
  }

  /// `filter(function, iterable)`: the items it gives are some of those of the iterable, read as it
  /// is gone through.
  pub(super) fn call_filter(&mut self, function: ExprId, iterable: ExprId) -> Option<Ty> {
    let function = self.infer_expr(function);
    let source = self.iterator_source(iterable);
    let elements = self.elements_of(&iterator_over(vec![source.clone()], IterOf::Elements));
    self.conditional += 1;
    self.quiet += 1;
    self.call_with(&function, vec![elements]);
    self.quiet -= 1;
    self.conditional -= 1;
    Some(self.list_on_python2(iterator_over(vec![source], IterOf::Elements)))
  }

  /// What a class holds under the name of a method made one of these ways.
  pub(super) fn descriptor_of(&mut self, name: &str, function: ExprId) -> Option<Ty> {
    let function_ty = self.infer_expr(function);
    if !matches!(function_ty, Ty::Function { .. }) {
      self.escape_expr(function, &function_ty);
      return Some(Ty::External);
    }
    let kind = match name {
      "staticmethod" => DescriptorKind::Static,
      "classmethod" => DescriptorKind::Class,
      _ => DescriptorKind::Property(None, None),
    };
    Some(Ty::Descriptor(kind, Box::new(function_ty)))
  }

  /// `property(getter, setter, deleter, doc)`, the last ones left out or `None` where it has none
  /// (Library Reference, `property`).
  pub(super) fn call_property(
    &mut self,
    getter: ExprId,
    setter: ExprId,
    rest: &[ExprId],
  ) -> Option<Ty> {
    let getter_ty = self.infer_expr(getter);
    let setter_ty = self.infer_expr(setter);
    let deleter_ty = rest.first().map(|deleter| self.infer_expr(*deleter));
    if let Some(doc) = rest.get(1) {
      self.infer_expr(*doc);
    }
    let function = |ty: Option<&Ty>| match ty {
      None | Some(Ty::None) => Some(None),
      Some(Ty::Function { id, .. }) => Some(Some(*id)),
      _ => None,
    };
    let (Ty::Function { .. }, Some(setter), Some(deleter)) =
      (&getter_ty, function(Some(&setter_ty)), function(deleter_ty.as_ref()))
    else {
      self.escape_expr(getter, &getter_ty);
      self.escape(&setter_ty);
      if let Some(deleter_ty) = &deleter_ty {
        self.escape(deleter_ty);
      }
      return Some(Ty::External);
    };
    // Followed where the attribute is assigned on an object known, and released with the
    // class's methods where code not followed has one (see `TyCheck::methods_of`).
    Some(Ty::Descriptor(
      DescriptorKind::Property(setter, deleter),
      Box::new(getter_ty),
    ))
  }

  /// `super()` in a method (Library Reference, `super`).
  pub(super) fn super_here(&mut self) -> Option<Ty> {
    let func = self.fn_stack.last()?.func?;
    let class = self.functions[func].class;
    let receiver = self
      .def(func)
      .params
      .first()
      .and_then(|param| self.scope.lookup(&param.name));
    let receiver = receiver.cloned();
    Some(match (class, receiver) {
      (Some(class), Some(receiver)) => self.super_of(class, receiver),
      _ => Ty::External,
    })
  }

  /// `format(value, spec)`, both known: the format specification mini-language (see
  /// `strings::format_spec`). Otherwise a string, by the value's `__format__`.
  pub(super) fn call_format(&mut self, value: ExprId, spec: ExprId) -> Option<Ty> {
    let module = self.module;
    let value_ty = self.infer_expr(value);
    let spec_ty = self.infer_expr(spec);
    let folded = match (self.piece(&value_ty), self.piece(&spec_ty)) {
      (Some(piece), Some(crate::infer::strings::Piece::Str(spec))) => {
        crate::infer::strings::format_spec(&piece, &spec)
      }
      _ => crate::infer::strings::Folded::NotKnown,
    };
    let span = module.span(value);
    let folded = self.folded(folded, span);
    self.used_unseen(&value_ty);
    Some(folded.unwrap_or(Ty::Str(None)))
  }

  /// `len(x)` only asks `x` how long it is: an `obj.__dict__` given is only read.
  pub(super) fn call_len(&mut self, object: ExprId) -> Option<Ty> {
    let module = self.module;
    let object_ty = self.read_only(object);
    if self.has_item_method(&object_ty, "__len__") == Some(false) {
      let message = format!("`{}` has no length: `len()` raises `TypeError`", self.show(&object_ty));
      self.error(Rule::NotSized, message, module.span(object));
      return Some(Ty::Error);
    }
    let known = match self.known_len(&object_ty) {
      Some(length) => Some(length as i64),
      None if matches!(object_ty, Ty::Ref(_)) => {
        match self.call_dunder(&object_ty, "__len__", Vec::new()) {
          Some(Ty::Int(known)) => known,
          _ => None,
        }
      }
      None => None,
    };
    Some(Ty::Int(known))
  }
}
