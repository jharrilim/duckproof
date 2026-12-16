//! `abc`.

use super::{Known, TyCheck, marked};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[Known::call("abc.abstractmethod", abstractmethod)];

/// `abc.abstractmethod(function)`: `function` itself, with `__isabstractmethod__` set on it.
fn abstractmethod(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  marked(this, args, "__isabstractmethod__")
}
