//! Lists, tuples, sets and dicts.
//!
//! Tuples are tracked element by element. The mutable collections are tracked by the join of
//! everything put into them, and never by length. Mutation is followed through the name (or
//! `name.attr`) the collection is reached by; a change made through an alias is not seen, which
//! can only hide element types, never invent them.

use diagnostics::TextRange;
use hir::{Expr, ExprId};

use super::TyCheck;
use crate::ty::Ty;

/// Element type of a collection display with these items; `Never` when empty.
pub(super) fn element_of(items: Vec<Ty>) -> Ty {
  if items.is_empty() {
    Ty::Never
  } else {
    Ty::union(items)
  }
}

fn boxed_join(a: &Ty, b: &Ty) -> Box<Ty> {
  Box::new(Ty::union([a.clone(), b.clone()]))
}

impl<'m> TyCheck<'m> {
  pub(super) fn infer_elements(&mut self, items: &[ExprId]) -> Ty {
    let items = items.iter().map(|item| self.infer_expr(*item)).collect();
    element_of(items)
  }

  pub(super) fn infer_subscript(&mut self, object: &Ty, index: &Ty, span: TextRange) -> Ty {
    match (object, index) {
      (Ty::List(elem), Ty::Int(_)) => elem.read_element(),
      (Ty::Tuple(items), Ty::Int(Some(index))) => {
        let len = items.len() as i64;
        let position = if *index < 0 { len + index } else { *index };
        match usize::try_from(position).ok().and_then(|i| items.get(i)) {
          Some(item) => item.clone(),
          None => {
            self.error(
              "type::index-out-of-range",
              format!("index {index} is out of range for `{object}`"),
              span,
            );
            Ty::Error
          }
        }
      }
      (Ty::Tuple(items), Ty::Int(None)) => Ty::union(items.iter().cloned()),
      (Ty::Dict { value, .. }, _) => value.read_element(),
      (Ty::Str(_), Ty::Int(_)) => Ty::Str(None),
      // TODO: `__getitem__` on instances, item constraints on parameters.
      _ => Ty::Unknown,
    }
  }

  /// Replaces the type of the collection that `place` evaluates to, when `place` is a name or
  /// an attribute of a named instance.
  fn update_place(&mut self, place: ExprId, ty: Ty) {
    match &self.module.exprs[place] {
      Expr::Name(name) => self.scope.narrow(name, ty),
      Expr::Attribute { object, attr } => self.assign_attribute(*object, attr, ty),
      _ => {}
    }
  }

  /// `object[index] = value`, where `object` has type `object_ty`.
  pub(super) fn assign_item(&mut self, object: ExprId, object_ty: &Ty, index: Ty, value: Ty) {
    let updated = match object_ty {
      Ty::List(elem) => Ty::List(boxed_join(elem, &value)),
      Ty::Dict { key, value: old } => Ty::Dict {
        key: boxed_join(key, &index),
        value: boxed_join(old, &value),
      },
      _ => return,
    };
    self.update_place(object, updated);
  }

  /// A method call on a list, set, dict or tuple, or `None` if `receiver_ty` is not one. `receiver`
  /// is the expression the method is called on, which a mutating method updates.
  pub(super) fn infer_collection_method(
    &mut self,
    receiver: ExprId,
    receiver_ty: &Ty,
    method: &str,
    args: &[Ty],
  ) -> Option<Ty> {
    let mut updated = None;
    let result = match (receiver_ty, method, args) {
      (Ty::List(elem), "append", [item]) | (Ty::List(elem), "insert", [_, item]) => {
        updated = Some(Ty::List(boxed_join(elem, item)));
        Ty::None
      }
      (Ty::List(elem), "extend", [other]) => {
        updated = Some(Ty::List(boxed_join(elem, &other.iter_element())));
        Ty::None
      }
      (Ty::List(elem) | Ty::Set(elem), "pop", _) => elem.read_element(),
      (Ty::List(_) | Ty::Tuple(_), "index" | "count", _) => Ty::Int(None),
      (Ty::List(_), "sort" | "reverse" | "clear" | "remove", _) => Ty::None,

      (Ty::Set(elem), "add", [item]) => {
        updated = Some(Ty::Set(boxed_join(elem, item)));
        Ty::None
      }
      (Ty::Set(_), "discard" | "remove" | "clear", _) => Ty::None,

      (Ty::Dict { value, .. }, "get", [_]) => Ty::union([value.read_element(), Ty::None]),
      (Ty::Dict { value, .. }, "get" | "pop", [_, default]) => {
        Ty::union([value.read_element(), default.clone()])
      }
      (Ty::Dict { value, .. }, "pop", [_]) => value.read_element(),
      (Ty::Dict { key, .. }, "keys", []) => Ty::List(Box::new(key.read_element())),
      (Ty::Dict { value, .. }, "values", []) => Ty::List(Box::new(value.read_element())),
      (Ty::Dict { key, value }, "items", []) => Ty::List(Box::new(Ty::Tuple(vec![
        key.read_element(),
        value.read_element(),
      ]))),
      (Ty::Dict { key, value }, "setdefault", [new_key, default]) => {
        updated = Some(Ty::Dict {
          key: boxed_join(key, new_key),
          value: boxed_join(value, default),
        });
        Ty::union([value.read_element(), default.clone()])
      }
      (Ty::Dict { key, value }, "update", [Ty::Dict { key: k, value: v }]) => {
        updated = Some(Ty::Dict {
          key: boxed_join(key, k),
          value: boxed_join(value, v),
        });
        Ty::None
      }
      (Ty::Dict { .. }, "clear", []) => Ty::None,

      (Ty::List(_) | Ty::Set(_) | Ty::Dict { .. }, "copy", []) => receiver_ty.clone(),

      // A method we do not know may put anything in a mutable collection.
      (Ty::List(_), _, _) => {
        updated = Some(Ty::List(Box::new(Ty::Unknown)));
        Ty::Unknown
      }
      (Ty::Set(_), _, _) => {
        updated = Some(Ty::Set(Box::new(Ty::Unknown)));
        Ty::Unknown
      }
      (Ty::Dict { .. }, _, _) => {
        updated = Some(Ty::Dict {
          key: Box::new(Ty::Unknown),
          value: Box::new(Ty::Unknown),
        });
        Ty::Unknown
      }
      (Ty::Tuple(_), _, _) => Ty::Unknown,
      _ => return None,
    };
    if let Some(updated) = updated {
      self.update_place(receiver, updated);
    }
    Some(result)
  }
}
