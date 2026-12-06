//! `inspect`.

use super::{Known, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[Known::call("inspect.isclass", isclass)];

/// `inspect.isclass(value)`: whether the value is a class, when what it is says. It only asks
/// what type the value is, as `isinstance` does, and keeps and changes nothing.
fn isclass(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [value] = args else {
    return None;
  };
  Some(Ty::Bool(this.is_class(value)))
}
