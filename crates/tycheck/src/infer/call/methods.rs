//! `receiver.method(...)`: what the receiver makes of the call (6.3.4).

use super::*;

/// What a method called on a receiver comes to.
pub(super) enum Method {
  /// What the call gives.
  Answered(Ty),
  /// The method, read but not called yet, and what the receiver is.
  Read(Ty, Ty),
}

impl<'m> TyCheck<'m> {
  /// Looks at the receiver of `receiver.method(...)` before deciding what the method is. A method of a
  /// collection, or of a module's namespace, is done here; any other is read, to be called.
  pub(super) fn called_method(
    &mut self,
    written: Written<'m>,
    object: ExprId,
    attr: &'m str,
    fallback: Option<Fallback<'m>>,
  ) -> Method {
    let Written { call, callee, args, keywords } = written;
    let object_ty = match attr {
      "items" | "keys" | "values" | "get" | "copy" if self.given(object).is_none() => self.read_only(object),
      _ => self.infer_expr(object),
    };
    // `None` has no such method: where the receiver is `None`, the call raises
    // `AttributeError` and the path goes no further. Where it goes on, it is the rest.
    let object_ty = match object_ty {
      Ty::Union(members) if !super::super::is_dunder(attr) && members.contains(&Ty::None) => {
        Ty::union(members.into_iter().filter(|member| *member != Ty::None))
      }
      object_ty => object_ty,
    };
    if fallback.is_none() && self.builtin_call_rejected(call, Some(&object_ty), attr, args, keywords) {
      return Method::Answered(Ty::Error);
    }
    // What `functools.lru_cache` gives a function to manage its cache: nothing of the
    // project's runs.
    if let Ty::Function { id, .. } = &object_ty
      && self.functions[*id].cached
      && matches!(attr, "cache_clear" | "cache_info" | "cache_parameters")
    {
      for arg in args {
        self.infer_expr(*arg);
      }
      return Method::Answered(match attr {
        "cache_clear" => Ty::None,
        _ => Ty::External,
      });
    }
    if keywords.is_empty()
      && fallback.is_none()
      && let Some(done) = self.default_set_or_delete(object, &object_ty, attr, args)
    {
      return Method::Answered(done);
    }
    // A method of `dict`, called on an object of a class that inherits from it and does not
    // define the method itself: called on the dict the object holds. That dict is reached
    // through the object, not through what the call is written on.
    let (object_ty, place) = match self.held_dict_for(&object_ty, attr) {
      Some(held) => (held, call),
      None => (object_ty, object),
    };
    if let Some(fallback) = fallback
      && (object_ty.is_collection()
        || matches!(object_ty, Ty::Tuple(_))
        || matches!(&object_ty, Ty::Union(members)
          if members.iter().all(|member| member.is_collection() || matches!(member, Ty::Tuple(_)))))
    {
      return Method::Answered(self.fall_back(fallback, callee, Some((Ty::External, Some((place, object_ty))))));
    }
    // A method of a module's namespace (`globals().update(...)`).
    if let Ty::Namespace(name) = &object_ty {
      let name = name.clone();
      let arg_tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();
      let keyword_tys: Vec<(String, Ty)> = keywords
        .iter()
        .map(|(keyword, value)| (keyword.clone(), self.infer_expr(*value)))
        .collect();
      return Method::Answered(self.namespace_method(&name, attr, &arg_tys, &keyword_tys));
    }
    if keywords.is_empty()
      && let Ty::Union(members) = &object_ty
      && members.len() <= MAX_UNION_CALLEES
      && members
        .iter()
        .all(|member| member.is_collection() || matches!(member, Ty::Tuple(_)))
    {
      return Method::Answered(self.call_on_each_collection(written, object, place, &object_ty, members, attr));
    }
    if object_ty.is_collection() || matches!(object_ty, Ty::Tuple(_)) {
      return Method::Answered(self.call_collection_method(written, object, place, &object_ty, attr));
    }
    let ty = self.infer_attribute(callee, object, &object_ty, attr);
    Method::Read(ty, object_ty)
  }

  /// `object.__setattr__(obj, name, value)` and `object.__delattr__(obj, name)`, or the same reached
  /// by `super()` past every class that defines its own: the assignment or deletion as the default
  /// does it, past any hook the object's class has (3.3.2).
  pub(super) fn default_set_or_delete(
    &mut self,
    object: ExprId,
    object_ty: &Ty,
    attr: &str,
    args: &'m [ExprId],
  ) -> Option<Ty> {
    if matches!(attr, "__setattr__" | "__delattr__")
      && let Some(bound) = match object_ty {
        _ if self.names_builtin(object, "object") => Some(None),
        Ty::Stub(stub) if &*stub.name == "builtins.object" => Some(None),
        Ty::Super { class, receiver } if self.super_reaches_object(*class, receiver, attr) => {
          Some(Some((**receiver).clone()))
        }
        _ => None,
      }
      // Given what it takes: otherwise it raises `TypeError`, as its stub says.
      && args.len() == usize::from(attr == "__setattr__") + 1 + usize::from(bound.is_none())
    {
      let arg_tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();
      let (object_expr, object, rest) = match bound {
        None => match arg_tys.split_first() {
          Some((object, rest)) => (args.first().copied(), object.clone(), rest.to_vec()),
          None => return Some(Ty::External),
        },
        Some(receiver) => (None, receiver, arg_tys),
      };
      let setting = attr == "__setattr__";
      match (setting, rest.as_slice()) {
        (true, [name, value]) if let Ty::Str(Some(name)) = self.load(name) => {
          self.default_assign(object_expr, &object, &name, value.clone());
          return Some(Ty::None);
        }
        (false, [name]) if let Ty::Str(Some(name)) = self.load(name) => {
          self.delete_attribute_as(object_expr, &object, &name, true);
          return Some(Ty::None);
        }
        _ => {
          self.note_given_unseen_names(&object);
          self.escape(&object);
          for value in &rest {
            self.escape(value);
          }
          return Some(Ty::External);
        }
      }
    }
    None
  }

  /// A method called on one of a few lists, sets, dicts or tuples (peewee's
  /// `model._meta.refs.items()` for a model that is one of several): it is called on each from the
  /// same state, what each gives is joined, and so is what each may have changed, since any of them
  /// is the one called.
  pub(super) fn call_on_each_collection(
    &mut self,
    written: Written<'m>,
    object: ExprId,
    place: ExprId,
    object_ty: &Ty,
    members: &ty::Members,
    attr: &str,
  ) -> Ty {
    let Written { call, callee, args, .. } = written;
    let mut members = members.clone();
    let arg_tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();
    // Taking an item out of an empty one raises: where it is that one, the path ends.
    // So does asking for one that is not there.
    if self.takes_what_is_not_there(object_ty, attr, &arg_tys, self.module.span(call)) {
      return Ty::Error;
    }
    members.make_mut().retain(|member| self.finds_nothing(member, attr, &arg_tys).is_none());
    self.note_size_change(object, object_ty, attr, &arg_tys, args, self.module.span(callee));
    let before = self.scope.clone();
    let mut results = Vec::new();
    let mut states = Vec::new();
    for member in &members {
      self.scope = before.clone();
      let result = self
        .as_one_of_several(|this| this.infer_collection_method(place, member, attr, &arg_tys))
        .unwrap_or(Ty::External);
      results.push(result);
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
    Ty::union(results)
  }

  /// A method called on a list, set, dict or tuple, which is held at `place`.
  pub(super) fn call_collection_method(
    &mut self,
    written: Written<'m>,
    object: ExprId,
    place: ExprId,
    object_ty: &Ty,
    attr: &str,
  ) -> Ty {
    let Written { call, callee, args, keywords } = written;
    let arg_tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();
    let keyword_tys: Vec<Ty> = keywords
      .iter()
      .map(|(_, keyword)| self.infer_expr(*keyword))
      .collect();
    // `sort(key=f)` calls `f` with each element and changes nothing about what the list
    // holds. Any other keyword argument is one we do not model: the method may keep it,
    // and is treated as one we do not know.
    let sorting =
      attr == "sort" && keywords.iter().all(|(k, _)| k == "key" || k == "reverse");
    // `d.update(other, name=value)`: `other`, then each keyword under its name.
    let updating = attr == "update"
      && !keywords.is_empty()
      && args.len() <= 1
      && matches!(self.load(object_ty), Ty::Dict { .. });
    let method = if keywords.is_empty() || sorting || updating {
      attr
    } else {
      "<with keywords>"
    };
    for ((keyword, _), ty) in keywords.iter().zip(&keyword_tys) {
      if sorting && keyword == "key" {
        let elements = if known_empty(&self.load(object_ty)) {
          Ty::Never
        } else {
          self.elements_of(object_ty)
        };
        self.call_key(ty, elements);
      } else if !sorting && !updating {
        self.escape(ty);
      }
    }
    if sorting && args.is_empty() && let Ty::List(element, Some(items)) = self.load(object_ty) {
      let given = |name: &str| {
        keywords
          .iter()
          .zip(&keyword_tys)
          .find(|((keyword, _), _)| keyword == name)
          .map(|(_, ty)| ty)
      };
      let (key, reverse) = (given("key"), given("reverse"));
      let sorted = match self.stands_for_several(object_ty) || self.scope.heap.is_declared(object_ty) {
        true => None,
        false => self.sorted_by(items.to_vec(), true, key, reverse),
      };
      // As many as there were, each any of them, where the order is not known.
      let count = items.len();
      let items = sorted.unwrap_or_else(|| vec![(*element).clone(); count]);
      let items = Some(crate::ty::Shared::new(items)).filter(|items| Ty::trackable(items));
      self.store_collection(Some(place), object_ty, Ty::List(element, items));
      return Ty::None;
    }
    let span = self.module.span(callee);
    if let Some(answered) = self.report_stub_lacks(object_ty, attr, span) {
      self.escape(object_ty);
      return answered;
    }
    let goes_through = match self.load(object_ty) {
      Ty::List(..) => method == "extend",
      Ty::Set(..) => SET_METHODS_OF_ITERABLES.contains(&method),
      _ => false,
    };
    if goes_through && args.iter().zip(&arg_tys).any(|(arg, ty)| self.cannot_go_through(*arg, ty)) {
      return Ty::Never;
    }
    if self.takes_what_is_not_there(object_ty, method, &arg_tys, self.module.span(call)) {
      return Ty::Error;
    }
    self.note_size_change(object, object_ty, method, &arg_tys, args, span);
    if updating {
      if let [other] = arg_tys.as_slice() {
        self.infer_collection_method(place, object_ty, "update", std::slice::from_ref(other));
      }
      let mut named = crate::ty::Entries::default();
      for ((keyword, _), ty) in keywords.iter().zip(keyword_tys) {
        let entry = crate::ty::Entry {
          value: ty,
          present: true,
        };
        if let Some(key) = crate::ty::Key::of(&Ty::Str(Some(keyword.clone().into()))) {
          named.insert(key, entry);
        }
      }
      return self
        .infer_collection_method(place, object_ty, "update", &[Ty::dict_of(named)])
        .unwrap_or(Ty::External);
    }
    self
      .infer_collection_method(place, object_ty, method, &arg_tys)
      .unwrap_or(Ty::External)
  }

  /// What a call through a name says of what the name holds: a parameter called, or a method of one,
  /// has to be callable this way, and a method called on `self` is one of the class.
  pub(super) fn note_call_through_name(&mut self, written: Written<'m>, call_args: &CallArgs<'_>) {
    let Written { call, callee, args, keywords } = written;
    let module = self.module;
    // Calling a parameter, or a method of one, requires it to be callable this way.
    let called = match &module.exprs[callee] {
      Expr::Name(name) => Some((name, CALL)),
      Expr::Attribute { object, attr } => match &module.exprs[*object] {
        // Not a method called by its `__dunder__` name; see `infer_attribute`.
        Expr::Name(name) if !super::super::is_dunder(attr) => Some((name, attr.as_str())),
        _ => None,
      },
      _ => None,
    };
    if let Some((name, attr)) = called
      && self.scope.is_open_param(name)
    {
      let shape = Ty::Callable {
        params: Some(
          call_args
            .arg_tys
            .iter()
            .map(|ty| argument_shape(&self.show(ty)))
            .collect(),
        ),
        keywords: keywords.iter().map(|(name, _)| name.into()).collect(),
        ret: Box::new(Ty::External),
      };
      if self.scope.constrain_param_as(name, attr, shape) && attr == CALL {
        self.note_use(callee, Need::Call);
      }
    }
    // `self.method(...)` in a method, or in a function or lambda nested in one: the object is
    // an instance of the class, so the method is the class's. Which one that is, is known once
    // the class body is complete.
    // So is one called through `super()`, which looks past the class.
    let (called_on_self, above) = match self.named_in_super(callee) {
      Some((name, attr)) => (Some((name, attr)), true),
      None => (called, false),
    };
    if let Some((name, attr)) = called_on_self
      && attr != CALL
      && self.following.depth == 0
      && self.quiet == 0
      && let Some((method, class)) = self.method_of_self(name)
    {
      self.self_calls.push(SelfCall {
        above,
        class,
        method,
        module: self.current,
        call,
        attr: attr.to_string(),
        args,
        arg_tys: call_args.arg_tys.iter().map(|ty| self.show(ty)).collect(),
        keywords,
        keyword_tys: call_args
          .keyword_tys
          .iter()
          .map(|ty| self.show(ty))
          .collect(),
        spread: None,
      });
    }
  }

  /// A parameter of ours handed to code that may set attributes on it: what we read from it
  /// afterwards is not something our caller has to provide.
  pub(super) fn note_what_call_mutates(
    &mut self,
    written: Written<'m>,
    callee_ty: &Ty,
    receiver: Option<ExprId>,
    pure: bool,
  ) {
    let Written { args, keywords, .. } = written;
    let module = self.module;
    let may_mutate = match callee_ty {
      Ty::Function { id, .. } => self.functions[*id].mutates.contains(&true),
      Ty::BoundMethod { function, .. } => match &**function {
        Ty::Function { id, .. } => self.functions[*id].mutates.contains(&true),
        _ => true,
      },
      _ => !pure,
    };
    if may_mutate {
      for arg in args.iter().chain(keywords.iter().map(|(_, arg)| arg)) {
        if let Expr::Name(name) = &module.exprs[*arg] {
          self.note_mutated(name);
        }
      }
    }
    // So may any method called on it.
    if let Some(receiver) = receiver
      && let Expr::Name(name) = &module.exprs[receiver]
    {
      self.note_mutated(name);
    }
  }
}
