//! `functools`.

use super::{Known, Maker, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[Known {
  name: "functools.wraps",
  maker: Some(Maker {
    takes: &[1],
    applied: wraps,
  }),
  base: None,
}];

/// `functools.wraps(wrapped)(wrapper)`: `wrapper` itself, given `wrapped`'s name, docstring and
/// the like. (It also keeps `wrapped` as `wrapper.__wrapped__`, which is not followed.)
fn wraps(_: &mut TyCheck<'_>, _: &[Ty], wrapper: Ty) -> Ty {
  wrapper
}
