//! `atexit`.

use super::{Known, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[Known::call("atexit.register", register)];

/// `atexit.register(func, *args)`: keeps `func` and `args`, to call `func` with them when the
/// interpreter exits, and returns `func`.
fn register(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let (func, _) = args.split_first()?;
  for arg in args {
    this.keep(arg);
  }
  Some(func.clone())
}
