//! `inspect`.

use super::{Known, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[Known::call("inspect.isclass", isclass)];

/// `inspect.isclass(value)`, when what the value is says.
fn isclass(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [value] = args else {
    return None;
  };
  this.is_class(value).map(|class| Ty::Bool(Some(class)))
}
