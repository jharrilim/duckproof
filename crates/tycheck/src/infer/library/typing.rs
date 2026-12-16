//! `typing`.

use super::{Base, Known, TyCheck, marked};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[
  Known::base("typing._Generic", Base::Generic),
  Known::call("typing.final", final_),
  Known::call("typing_extensions.final", final_),
  Known::call("typing.override", override_),
  Known::call("typing_extensions.override", override_),
];

/// `typing.final(f)`: `f` itself, with `__final__` set on it.
fn final_(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  marked(this, args, "__final__")
}

/// `typing.override(method)`: `method` itself, with `__override__` set on it.
fn override_(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  marked(this, args, "__override__")
}
