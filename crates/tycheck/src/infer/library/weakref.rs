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
  // Looking a key up in a dict of weak references (`get`, `in`, `[]`) hashes the key and
  // compares it, and keeps and calls nothing (Library Reference, `weakref.WeakKeyDictionary`,
  // `weakref.WeakValueDictionary`): where that runs nothing of the project's, the key is
  // only read. What it gives is what was put in, which was handed to code not followed.
  Known::call("weakref.WeakKeyDictionary.get", looked_up),
  Known::call("weakref.WeakValueDictionary.get", looked_up),
  Known::call("weakref.WeakKeyDictionary.__getitem__", looked_up),
  Known::call("weakref.WeakValueDictionary.__getitem__", looked_up),
  Known::call("weakref.WeakKeyDictionary.__contains__", contains),
  Known::call("weakref.WeakValueDictionary.__contains__", contains),
];

/// `d.get(key)`, `d.get(key, default)` or `d[key]`: what was put in under it, or the default.
fn looked_up(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let (key, default) = match args {
    [key] => (key, None),
    [key, default] => (key, Some(default)),
    _ => return None,
  };
  if !this.looked_up_by_default(key) {
    return None;
  }
  Some(match default {
    Some(default) => Ty::union([Ty::External, default.clone()]),
    None => Ty::External,
  })
}

/// `key in d`: whether it is there, not known.
fn contains(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [key] = args else {
    return None;
  };
  this.looked_up_by_default(key).then_some(Ty::Bool(None))
}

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
