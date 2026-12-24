//! What a call goes through: whether a value can be iterated over, whether it answers `in`, and what
//! going through it gives (3.3.7, glossary "iterable").

use super::*;

impl<'m> TyCheck<'m> {
  /// The type of the elements of the iterable `iterable`, for a builtin that goes through them.
  /// For anything but the collections we model, iterating runs code we do not follow, so the
  /// object is forgotten and its elements are unknown.
  pub(in crate::infer) fn consume_iterable(&mut self, iterable: ExprId) -> Ty {
    let ty = self.read_only(iterable);
    let held = self.load(&ty);
    self.elements_consumed(iterable, &ty, held)
  }

  /// What [`Self::consume_iterable`] gives where `iterable` gave `ty`, or `None` when that is known to be
  /// empty; with how many items going through it gives, when that is known (see
  /// [`Self::known_len`]): as it was before anything went through it.
  pub(in crate::infer) fn consume_counted(&mut self, iterable: ExprId, ty: Ty) -> (Option<Ty>, Option<usize>) {
    let held = self.load(&ty);
    if known_empty(&held) {
      return (None, Some(0));
    }
    let count = self.known_len(&ty);
    (Some(self.elements_consumed(iterable, &ty, held)), count)
  }

  /// What an iterator made from the value of `iterable` goes through (see
  /// [`crate::ty::ViewOf::Iterator`]), and whether that is the object itself: a list, set or
  /// dict, whose items may change before the iterator gets to them. Anything else is an
  /// [`Ty::Iterable`] of what it gives, which nothing changes.
  pub(in crate::infer) fn iterator_source(&mut self, iterable: ExprId) -> (Ty, bool) {
    let ty = self.read_only(iterable);
    let held = self.load(&ty);
    if self.changes_under_iterator(&ty) {
      return (ty, true);
    }
    let elements = self.elements_consumed(iterable, &ty, held);
    (Ty::Iterable(Box::new(elements)), false)
  }

  /// As [`Self::iterator_source`], for a value handed to a function of a library.
  pub(in crate::infer) fn iterator_source_handed(&mut self, iterable: &Ty) -> (Ty, bool) {
    if self.changes_under_iterator(iterable) {
      return (iterable.clone(), true);
    }
    (Ty::Iterable(Box::new(self.elements_handed(iterable))), false)
  }

  /// Whether `ty` is an object whose items an iterator made from it reads only as it is gone
  /// through, and which may change before then (a list, set or dict), or one of several such.
  pub(super) fn changes_under_iterator(&self, ty: &Ty) -> bool {
    let changes = |one: &Ty| {
      matches!(one, Ty::Ref(_))
        && matches!(self.load(one), Ty::List(..) | Ty::Set(..) | Ty::Dict { .. })
    };
    match ty {
      Ty::Union(members) => members.iter().all(changes),
      one => changes(one),
    }
  }

  /// Those of `members`, a value that is one of them, that going through gives items of (see
  /// [`crate::ty::holding_something`]).
  pub(in crate::infer) fn holding_something<'a>(&self, members: &'a [Ty]) -> Vec<&'a Ty> {
    crate::ty::holding_something(members, &|member: &Ty| self.load(member))
  }

  /// What going through `iterable`, a value handed to a function of a library that goes
  /// through it, gives: what a collection modelled holds, what a stub class declares, or what
  /// an object of the project's own methods give. Anything else is handed on, its items not
  /// known. Whether it can be gone through at all is the stub's to say, where it is checked.
  pub(in crate::infer) fn elements_handed(&mut self, iterable: &Ty) -> Ty {
    if let Ty::Union(members) = iterable {
      let members: Vec<Ty> = self.holding_something(members).into_iter().cloned().collect();
      return Ty::union(members.iter().map(|member| self.elements_handed(member)));
    }
    match self.load(iterable) {
      held @ (Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Range(_)
      | Ty::Iterable(_)
      | Ty::Iterator(_)) => held.iter_element(),
      Ty::StubInstance(stub, arguments) => self.stub_elements(&stub, &arguments, 0).declared_deep(),
      _ => self.elements_through_methods(iterable).unwrap_or_else(|| {
        self.escape(iterable);
        Ty::External
      }),
    }
  }

  pub(in crate::infer) fn elements_consumed(&mut self, iterable: ExprId, ty: &Ty, held: Ty) -> Ty {
    match held {
      Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Range(_)
      | Ty::Iterable(_)
      | Ty::Iterator(_) => held.iter_element(),
      // What the stub of its class says iterating over it gives.
      Ty::StubInstance(stub, arguments) => self.stub_elements(&stub, &arguments, 0).declared_deep(),
      _ if self.is_iterable(ty) == Some(false) => {
        let message = format!("`{}` is not iterable", self.show(ty));
        self.error(Rule::NotIterable, message, self.module.span(iterable));
        self.usage.consumed_not_iterable = true;
        Ty::Never
      }
      // One of several, none of which runs code of the project's when gone through.
      Ty::Union(members) if members.iter().all(|member| member.instance_class().is_none()) => {
        self.elements_handed(ty)
      }
      // An object of the project's is gone through with its own methods, as a loop does.
      _ => self.elements_through_methods(ty).unwrap_or_else(|| {
        self.escape_expr(iterable, ty);
        Ty::External
      }),
    }
  }

  /// Whether a value of type `ty` can be iterated over, when that is certain either way.
  /// Whether `in` can look through a value of type `ty`, when that is certain either way: it
  /// asks the class's `__contains__`, or goes through it as a loop does.
  pub(in crate::infer) fn supports_membership(&self, ty: &Ty) -> Option<bool> {
    match &self.load(ty) {
      Ty::Instance { class, .. } if self.class_attribute(*class, CONTAINS).is_some() => Some(true),
      held => self.is_iterable(held),
    }
  }

  /// What `expr` gives is gone through to the end where it is written (see
  /// [`TyCheck::run_through`]).
  pub(in crate::infer) fn runs_through(&mut self, expr: ExprId) {
    if matches!(
      self.module.exprs[expr],
      Expr::Call { .. } | Expr::ForwardingCall { .. } | Expr::UnpackingCall { .. }
    ) {
      self.run_through.insert((self.current, expr));
    }
  }

  /// Reports that `ty`, what `expr` gives, cannot be gone through where Python goes through it
  /// there and then, if it certainly has no iterator to give (3.3.7): `TypeError` is raised.
  pub(in crate::infer) fn cannot_go_through(&mut self, expr: ExprId, ty: &Ty) -> bool {
    let never = self.has_no_iterator(ty);
    if never {
      let message = format!("`{}` is not iterable", self.show(ty));
      self.error(Rule::NotIterable, message, self.module.span(expr));
    }
    never
  }

  /// Whether `ty` certainly has no iterator to give, not only by what a stub lists.
  pub(in crate::infer) fn has_no_iterator(&self, ty: &Ty) -> bool {
    let outer = self.relied.on_stub.replace(false);
    let never = self.is_iterable(ty) == Some(false);
    let on_stub = self.relied.on_stub.replace(outer);
    never && !on_stub
  }

  pub(in crate::infer) fn is_iterable(&self, ty: &Ty) -> Option<bool> {
    let held = self.load(ty);
    match &held {
      Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Range(_)
      | Ty::Iterable(_)
      | Ty::Iterator(_) => Some(true),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::Function { .. }
      | Ty::BoundMethod { .. } => Some(false),
      held if held.is_coroutine() => Some(false),
      Ty::Instance { class, .. } => {
        let opaque = self.is_opaque(*class);
        match self.class_attribute(*class, ITER) {
          // `__iter__ = None` says it is not, whatever else it has (peewee's columns).
          Some(Ty::None) if !opaque => Some(false),
          Some(Ty::None) => None,
          Some(_) => Some(true),
          // `__getitem__` alone also makes an object iterable.
          None if self.class_attribute(*class, "__getitem__").is_some() => Some(true),
          None if opaque => None,
          None => Some(false),
        }
      }
      _ => None,
    }
  }

  /// Whether an item of `object` cannot be assigned (`dunder` is `__setitem__`) or deleted
  /// (`__delitem__`), its type certainly having no such method (3.3.7): reported, at `at`. On
  /// Python 2, `__setslice__` and `__delslice__` may answer for a slice, which `sliced` says it is.
  pub(in crate::infer) fn refuses_change(&mut self, object: &Ty, dunder: &str, sliced: bool, at: TextRange) -> bool {
    if sliced && self.on_python2() || self.has_item_method(object, dunder) != Some(false) {
      return false;
    }
    let what = if dunder == "__setitem__" { "assignment" } else { "deletion" };
    let message = format!("`{}` does not support item {what}", self.show(object));
    self.error(Rule::NotSubscriptable, message, at);
    true
  }

  /// Whether a value of `ty`'s type has the method `dunder` (`__len__`, `__getitem__`,
  /// `__setitem__` or `__delitem__`), which Python looks up on the type (3.3.12): `Some(false)`
  /// where it certainly has not, and `len()` or a subscript raises `TypeError`. A class is subscripted through `__class_getitem__`,
  /// and is not asked here.
  pub(in crate::infer) fn has_item_method(&self, ty: &Ty, dunder: &str) -> Option<bool> {
    // Only a refusal rests on what is taken on trust: asking otherwise leaves that as it was.
    let relied = self.relied.on_declared.get();
    let has = self.item_method_of(ty, dunder);
    if has != Some(false) {
      self.relied.on_declared.set(relied);
    }
    has
  }

  /// [`TyCheck::has_item_method`], whatever it rests on.
  pub(super) fn item_method_of(&self, ty: &Ty, dunder: &str) -> Option<bool> {
    let held = self.load(ty);
    let getitem = dunder == "__getitem__";
    let changes = matches!(dunder, "__setitem__" | "__delitem__");
    match &held {
      Ty::Set(..) | Ty::Tuple(_) | Ty::TupleOf(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::Range(_) if changes => Some(false),
      Ty::Set(..) => Some(!getitem),
      Ty::List(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Str(_)
      | Ty::StrAround(_)
      | Ty::Range(_) => Some(true),
      // A generator, or what `map`, `filter`, `zip` and the like give: an iterator has neither.
      Ty::Iterator(_)
      | Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::Function { .. }
      | Ty::BoundMethod { .. } => Some(false),
      held if held.is_coroutine() => Some(false),
      Ty::Instance { class, .. } => {
        let opaque = self.is_opaque(*class);
        match self.class_attribute(*class, dunder) {
          Some(Ty::None) if !opaque => Some(false),
          Some(_) => Some(true),
          None if opaque => None,
          None => Some(false),
        }
      }
      _ => None,
    }
  }
}
