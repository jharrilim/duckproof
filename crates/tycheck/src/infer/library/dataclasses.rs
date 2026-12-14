//! `dataclasses`.

use super::{Known, Maker, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[Known {
  name: "dataclasses.dataclass",
  call: Some(dataclass),
  maker: Some(Maker {
    takes: &[0],
    keywords: true,
    applied: |this, made_with, applied_to| match applied_to {
      [one] => Some(applied(this, made_with, one.clone())),
      _ => None,
    },
  }),
  base: None,
  gaps: false,
}];

/// `dataclass(cls)`: the class itself, given the `__init__` it makes (see
/// `TyCheck::make_dataclass`), when the checker wrote that out for it; otherwise nothing is
/// said of it here.
fn dataclass(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  match args {
    [class @ Ty::Class { id, .. }] if this.classes[*id].dataclass => Some(class.clone()),
    _ => None,
  }
}

/// `dataclass(frozen=True)(cls)`: as `dataclass(cls)`. What `frozen`, `eq` and the rest add
/// (`__setattr__` that raises, `__eq__`, `__hash__`) is not followed.
fn applied(this: &mut TyCheck<'_>, _: &[Ty], class: Ty) -> Ty {
  match dataclass(this, std::slice::from_ref(&class)) {
    Some(class) => class,
    None => {
      this.escape(&class);
      Ty::External
    }
  }
}
