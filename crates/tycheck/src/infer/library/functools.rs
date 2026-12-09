//! `functools`.

use super::{Known, Maker, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[
  Known::maker(
    "functools.wraps",
    Maker {
      takes: &[1],
      keywords: false,
      applied: wraps,
    },
  ),
  Known::call("functools.reduce", reduce),
];

/// `functools.wraps(wrapped)(wrapper)`: `wrapper` itself, given `wrapped`'s name, docstring and
/// the like, so that its own `__name__` is no longer what its definition says. (It also keeps
/// `wrapped` as `wrapper.__wrapped__`, which is not followed.)
fn wraps(this: &mut TyCheck<'_>, _: &[Ty], wrapper: Ty) -> Ty {
  let mut functions = Vec::new();
  wrapper.functions(&mut functions);
  for id in functions {
    this.functions[id].renamed = true;
  }
  wrapper
}

/// `functools.reduce(function, iterable[, initial])`: `function` called with what it gave so far
/// (at first `initial`, or else the first item) and each item in turn, giving what it gave last;
/// so with no `initial` and one item, that item, and `function` is not called. Only for items
/// known one by one (a tuple, or a list of known items); otherwise it is said nothing of.
fn reduce(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let (function, iterable, initial) = match args {
    [function, iterable] => (function, iterable, None),
    [function, iterable, initial] => (function, iterable, Some(initial)),
    _ => return None,
  };
  let items = match this.load(iterable) {
    Ty::Tuple(items) => items,
    Ty::List(_, Some(items)) => items.into_inner(),
    _ => return None,
  };
  let mut items = items.into_iter();
  // No items and no `initial` raises `TypeError`, which the stub says nothing of.
  let mut done = match initial {
    Some(initial) => initial.clone(),
    None => items.next()?,
  };
  for item in items {
    done = this.call_with(function, vec![done, item]);
  }
  Some(done)
}
