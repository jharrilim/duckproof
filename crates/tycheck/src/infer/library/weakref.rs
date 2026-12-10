//! `weakref`.

use super::{Known, Maker, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[
  // `weakref.ref(obj)`: a reference that gives `obj` back when called, or `None` once `obj` is
  // gone. It runs nothing, and keeps `obj` only weakly. With a callback, not declared here.
  Known::maker(
    "weakref.ReferenceType",
    Maker {
      takes: &[1],
      keywords: false,
      applied: dereferenced,
    },
  ),
  // `weakref.WeakMethod(method)`: the same, for a bound method.
  Known::maker(
    "weakref.WeakMethod",
    Maker {
      takes: &[1],
      keywords: false,
      applied: dereferenced,
    },
  ),
  Known::call("weakref.finalize", finalize),
];

/// Calling what `weakref.ref(obj)` made, with nothing: `obj`, or `None` once it is gone.
fn dereferenced(_: &mut TyCheck<'_>, made_with: &[Ty], applied: &[Ty]) -> Option<Ty> {
  match (made_with, applied) {
    ([object], []) => Some(Ty::union([object.clone(), Ty::None])),
    _ => None,
  }
}

/// `weakref.finalize(obj, func, *args)`: keeps `func` and `args`, not `obj`, and calls `func`
/// with `args` once `obj` is collected, or at exit (see `TyCheck::collection_hook`).
fn finalize(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [_, func, rest @ ..] = args else {
    return None;
  };
  this.collection_hook(func, rest);
  Some(this.stub_object("weakref", "finalize"))
}
