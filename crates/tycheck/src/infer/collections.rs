//! Lists, tuples, sets and dicts.
//!
//! Tuples are tracked element by element. The mutable collections are tracked by the join of
//! everything put into them, and never by length. Each carries the identity of the object it is,
//! so a change made through one name reaches every other holder of the same object.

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

/// Element type after adding `item` to a collection of `elem`.
fn added(elem: &Ty, item: &Ty) -> Box<Ty> {
  Box::new(Ty::union([elem.clone(), item.clone()]))
}

/// Element type after something was removed from a collection of `elem`. Elements that remain
/// are still of that type, but with several kinds of element, a whole kind may now be gone, and
/// a kind that may be gone must not be reported on.
fn removed(elem: &Ty) -> Box<Ty> {
  Box::new(match elem {
    Ty::Union(_) => Ty::Unknown,
    elem => elem.clone(),
  })
}

/// Element type after an element of a collection of `elem` was replaced by `item`: both an
/// addition and a removal.
fn replaced(elem: &Ty, item: &Ty) -> Box<Ty> {
  removed(&added(elem, item))
}

impl<'m> TyCheck<'m> {
  pub(super) fn infer_elements(&mut self, items: &[ExprId]) -> Ty {
    let items = items.iter().map(|item| self.infer_expr(*item)).collect();
    element_of(items)
  }

  pub(super) fn infer_subscript(&mut self, object: &Ty, index: &Ty, span: TextRange) -> Ty {
    match (object, index) {
      (Ty::List(elem, _), Ty::Int(_)) => elem.read_element(),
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

  /// Records that the collection `before`, reached through `place`, is now `after`. Every
  /// holder of the same object sees the change. A collection that only may be the same object
  /// may or may not have changed, so its contents are forgotten.
  fn store_collection(&mut self, place: ExprId, before: &Ty, after: Ty) {
    let Some(target) = before.object_ref() else {
      return;
    };
    self.scope.walk_values_mut(&mut |ty| {
      let Some(object) = ty.object_ref() else {
        return true;
      };
      if object.is(&target) {
        *ty = after.clone();
        // What was just stored is up to date; do not walk into it.
        return false;
      }
      if object.may_be(&target) && !ty.same_contents(&after) {
        ty.forget_contents();
      }
      true
    });

    // The place it was reached through certainly holds it, whatever its identity.
    match &self.module.exprs[place] {
      Expr::Name(name) => self.scope.narrow(name, after),
      Expr::Attribute { object, attr } => {
        // `object` has been inferred once already, as part of `place`.
        self.quiet += 1;
        self.assign_attribute(*object, attr, after);
        self.quiet -= 1;
      }
      _ => {}
    }
  }

  /// `object[index] = value`, where `object` has type `object_ty`.
  pub(super) fn assign_item(&mut self, object: ExprId, object_ty: &Ty, index: Ty, value: Ty) {
    let updated = match object_ty {
      // Assigning to a list index replaces an element.
      Ty::List(elem, identity) => Ty::List(replaced(elem, &value), *identity),
      // Assigning to a dict key adds an entry or replaces one.
      Ty::Dict {
        key,
        value: old,
        identity,
      } => Ty::Dict {
        key: replaced(key, &index),
        value: replaced(old, &value),
        identity: *identity,
      },
      _ => return,
    };
    self.store_collection(object, object_ty, updated);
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
      (Ty::List(elem, id), "append", [item]) | (Ty::List(elem, id), "insert", [_, item]) => {
        updated = Some(Ty::List(added(elem, item), *id));
        Ty::None
      }
      (Ty::List(elem, id), "extend", [other]) => {
        updated = Some(Ty::List(added(elem, &other.iter_element()), *id));
        Ty::None
      }
      (Ty::List(elem, id), "pop", _) => {
        updated = Some(Ty::List(removed(elem), *id));
        elem.read_element()
      }
      (Ty::List(elem, id), "remove", [_]) => {
        updated = Some(Ty::List(removed(elem), *id));
        Ty::None
      }
      (Ty::List(_, id), "clear", []) => {
        updated = Some(Ty::List(Box::new(Ty::Never), *id));
        Ty::None
      }
      (Ty::List(..) | Ty::Tuple(_), "index" | "count", _) => Ty::Int(None),
      (Ty::List(..), "sort" | "reverse", _) => Ty::None,
      (Ty::List(elem, _), "copy", []) => Ty::List(elem.clone(), self.fresh_object()),

      (Ty::Set(elem, id), "add", [item]) => {
        updated = Some(Ty::Set(added(elem, item), *id));
        Ty::None
      }
      (Ty::Set(elem, id), "pop", []) => {
        updated = Some(Ty::Set(removed(elem), *id));
        elem.read_element()
      }
      (Ty::Set(elem, id), "discard" | "remove", [_]) => {
        updated = Some(Ty::Set(removed(elem), *id));
        Ty::None
      }
      (Ty::Set(_, id), "clear", []) => {
        updated = Some(Ty::Set(Box::new(Ty::Never), *id));
        Ty::None
      }
      (Ty::Set(elem, _), "copy", []) => Ty::Set(elem.clone(), self.fresh_object()),

      (Ty::Dict { value, .. }, "get", [_]) => Ty::union([value.read_element(), Ty::None]),
      (Ty::Dict { value, .. }, "get", [_, default]) => {
        Ty::union([value.read_element(), default.clone()])
      }
      (
        Ty::Dict {
          key,
          value,
          identity,
        },
        "pop",
        [_] | [_, _],
      ) => {
        updated = Some(Ty::Dict {
          key: removed(key),
          value: removed(value),
          identity: *identity,
        });
        match args {
          [_, default] => Ty::union([value.read_element(), default.clone()]),
          _ => value.read_element(),
        }
      }
      (Ty::Dict { key, .. }, "keys", []) => {
        Ty::List(Box::new(key.read_element()), self.fresh_object())
      }
      (Ty::Dict { value, .. }, "values", []) => {
        Ty::List(Box::new(value.read_element()), self.fresh_object())
      }
      (Ty::Dict { key, value, .. }, "items", []) => {
        let item = Ty::Tuple(vec![key.read_element(), value.read_element()]);
        Ty::List(Box::new(item), self.fresh_object())
      }
      (
        Ty::Dict {
          key,
          value,
          identity,
        },
        "setdefault",
        [new_key, default],
      ) => {
        updated = Some(Ty::Dict {
          key: added(key, new_key),
          value: added(value, default),
          identity: *identity,
        });
        Ty::union([value.read_element(), default.clone()])
      }
      (
        Ty::Dict {
          key,
          value,
          identity,
        },
        "update",
        [
          Ty::Dict {
            key: k, value: v, ..
          },
        ],
      ) => {
        // Entries are added, and existing ones may be replaced.
        updated = Some(Ty::Dict {
          key: replaced(key, k),
          value: replaced(value, v),
          identity: *identity,
        });
        Ty::None
      }
      (Ty::Dict { identity, .. }, "clear", []) => {
        updated = Some(Ty::Dict {
          key: Box::new(Ty::Never),
          value: Box::new(Ty::Never),
          identity: *identity,
        });
        Ty::None
      }
      (Ty::Dict { key, value, .. }, "copy", []) => Ty::Dict {
        key: key.clone(),
        value: value.clone(),
        identity: self.fresh_object(),
      },

      // A method we do not know may do anything to a mutable collection.
      (Ty::List(..) | Ty::Set(..) | Ty::Dict { .. }, _, _) => {
        let mut forgotten = receiver_ty.clone();
        forgotten.forget_contents();
        updated = Some(forgotten);
        Ty::Unknown
      }
      (Ty::Tuple(_), _, _) => Ty::Unknown,
      _ => return None,
    };
    if let Some(updated) = updated {
      self.store_collection(receiver, receiver_ty, updated);
    }
    Some(result)
  }
}
