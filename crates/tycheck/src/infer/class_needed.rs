//! Where Python needs a class and is given something that is not one: `isinstance` and `issubclass`,
//! the bases of a `class` statement (8.8), and `raise` and `except`, which need one built on
//! `BaseException` (7.8, 8.4). Each raises `TypeError`.

use super::*;
use crate::stubs::StubItem;

impl<'m> TyCheck<'m> {
  /// Whether `ty` is certainly no class, nor anything that could pass for one where a class is asked
  /// for: an object of a class of the project's may have `__bases__`, or a method that answers. Not a
  /// tuple, which may stand for the classes in it: where it may not, that is asked besides.
  fn is_no_class(&self, ty: &Ty) -> bool {
    match self.load(ty) {
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::Str(_)
      | Ty::StrAround(_)
      | Ty::None
      | Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Range(_)
      | Ty::Iterator(_)
      | Ty::Function { .. }
      | Ty::BoundMethod { .. }
      | Ty::Module(_) => self.dict_class(ty).is_none(),
      Ty::Instance { .. } => ["__bases__", "__instancecheck__", "__subclasscheck__", "__mro_entries__"]
        .iter()
        .all(|name| self.has_attribute(ty, name) == Some(false)),
      Ty::Union(members) => members.iter().all(|member| self.is_no_class(member)),
      _ => false,
    }
  }

  /// `isinstance(object, class)`, or `issubclass` with `subclass`: reports what is asked about where it
  /// is no class. Whether it did. `answers` is what `object` is known to be of one class.
  ///
  /// A tuple is gone through until one of its classes is found to match: what comes after is not
  /// looked at. `None` is left to [`Self::refuses_none`], which knows every function that does.
  pub(super) fn asks_no_class(
    &mut self,
    class_expr: ExprId,
    class: &Ty,
    answers: &impl Fn(&Self, ExprId, &Ty) -> Option<bool>,
    function: &str,
  ) -> bool {
    if self.on_python2() || *class == Ty::None {
      return false;
    }
    let Some((at, ty)) = self.no_class_reached(class_expr, class, answers).ok().flatten() else {
      return false;
    };
    let message = format!("`{}` is not a class: `{function}()` raises `TypeError`", self.show(&ty));
    self.error(Rule::NotAClass, message, self.module.span(at));
    true
  }

  /// The first thing looked at in `class` that is no class. `Ok(None)` where all of it is looked at and
  /// there is none; `Err` where it stops before, or may.
  fn no_class_reached(
    &self,
    class_expr: ExprId,
    class: &Ty,
    answers: &impl Fn(&Self, ExprId, &Ty) -> Option<bool>,
  ) -> Result<Option<(ExprId, Ty)>, ()> {
    if let Ty::Tuple(classes) = class {
      let written = match &self.module.exprs[class_expr] {
        Expr::Tuple(items) if items.len() == classes.len() => Some(items),
        _ => None,
      };
      for (index, class) in classes.iter().enumerate() {
        let at = written.map_or(class_expr, |items| items[index]);
        if let Some(found) = self.no_class_reached(at, class, answers)? {
          return Ok(Some(found));
        }
      }
      return Ok(None);
    }
    if self.is_no_class(class) {
      return Ok(Some((class_expr, class.clone())));
    }
    match answers(self, class_expr, class) {
      Some(false) => Ok(None),
      _ => Err(()),
    }
  }

  /// `issubclass(object, class)`: reports `object` where it is no class. Asked only by a class whose
  /// metaclass does not answer for itself (3.3.4), so not where `class` is an empty tuple.
  pub(super) fn asked_of_no_class(&mut self, object_expr: ExprId, object: &Ty, class: &Ty) -> bool {
    let first = match class {
      Ty::Tuple(classes) => classes.first(),
      one => Some(one),
    };
    let asks = match first {
      Some(Ty::Class { id, .. }) => {
        self.metaclass_hook(*id, "__subclasscheck__").is_none() && !self.is_opaque(*id)
      }
      Some(Ty::Stub(stub)) => matches!(&*self.stdlib.get(stub.id), StubItem::Class { .. }),
      _ => false,
    };
    if self.on_python2() || !asks || *object == Ty::None || !self.is_no_class(object) {
      return false;
    }
    let message = format!("`{}` is not a class: `issubclass()` raises `TypeError`", self.show(object));
    self.error(Rule::NotAClass, message, self.module.span(object_expr));
    true
  }

  /// Reports a base that is no class, `base`, of a class statement with nothing but bases. One that says what
  /// to take in its place (`__mro_entries__`, 3.3.3.2) is none.
  pub(super) fn base_is_no_class(&mut self, base: ExprId, ty: &Ty) {
    let members = match ty {
      Ty::Union(members) => members.to_vec(),
      one => vec![one.clone()],
    };
    // An object of a class of the project's has its class called with a name, bases and a
    // namespace, which it may take.
    let certain = members.iter().all(|member| {
      let held = self.load(member);
      let plain = match &held {
        Ty::Module(_) => true,
        Ty::Instance { .. } => false,
        _ => self.has_attribute(member, "__mro_entries__") == Some(false),
      };
      plain && (self.is_no_class(member) || matches!(held, Ty::Tuple(_) | Ty::TupleOf(_)))
    });
    if certain && !self.on_python2() {
      let message = format!("`{}` is not a class: a class cannot inherit from it", self.show(ty));
      self.error(Rule::NotAClass, message, self.module.span(base));
    }
  }

  /// Whether `ty`, or with `or_object` the class it is an object of, is certainly not built on
  /// `BaseException`.
  fn is_no_exception(&self, ty: &Ty, or_object: bool) -> bool {
    let Some(base) = self.builtin_exception("BaseException") else {
      return false;
    };
    let ty = ty.undeclared().0;
    match ty {
      Ty::Union(members) => return members.iter().all(|member| self.is_no_exception(member, or_object)),
      Ty::Class { id, .. } => return self.inherits_library(*id, base) == Some(false),
      Ty::Stub(stub) => {
        return match &*self.stdlib.get(stub.id) {
          StubItem::Class { source, .. } => source == "builtins" && self.library_subclass(stub.id, base) == Some(false),
          _ => false,
        };
      }
      _ => {}
    }
    match self.class_of(ty) {
      Some(class) if or_object => self.inherits_library(class, base) == Some(false),
      // One whose class is built on `tuple` is caught as a tuple is.
      Some(class) => !self.is_opaque(class) && self.classes[class].mro.iter().all(|base| !self.classes[*base].outside),
      // A tuple may be caught, but for one in another, which `catches_no_exception` asks for.
      None if matches!(ty, Ty::Tuple(_)) => or_object,
      None => !matches!(self.load(ty), Ty::Instance { .. }) && self.is_no_class(ty),
    }
  }

  /// `raise value`: reports what cannot be raised (7.8): Python raises `TypeError` instead.
  pub(super) fn raises_no_exception(&mut self, value: ExprId, ty: &Ty) {
    // Meant for `NotImplementedError`: the object operators give where they do not know the other side.
    let not_implemented = self.names_builtin(value, "NotImplemented");
    if self.on_python2() || !(not_implemented || self.is_no_exception(ty, true)) {
      return;
    }
    let shown = match not_implemented {
      true => "NotImplemented".to_string(),
      false => self.show(ty).to_string(),
    };
    let message = format!("`{shown}` is not an exception: raising it raises `TypeError`");
    self.error(Rule::NotAnException, message, self.module.span(value));
  }

  /// `except exception:`, reached as something was raised: reports what cannot be caught (8.4.1), itself or
  /// in a tuple, all of which is looked at.
  pub(super) fn catches_no_exception(&mut self, exception: ExprId, ty: &Ty) {
    if self.on_python2() {
      return;
    }
    let (at, ty) = match ty {
      Ty::Tuple(classes) => {
        let Some(index) = classes.iter().position(|class| matches!(class, Ty::Tuple(_)) || self.is_no_exception(class, false)) else {
          return;
        };
        let at = match &self.module.exprs[exception] {
          Expr::Tuple(items) if items.len() == classes.len() => items[index],
          _ => exception,
        };
        (at, classes[index].clone())
      }
      one if self.is_no_exception(one, false) => (exception, one.clone()),
      _ => return,
    };
    let message = format!("`{}` is not an exception class: catching it raises `TypeError`", self.show(&ty));
    self.error(Rule::NotAnException, message, self.module.span(at));
  }
}
