//! `itertools`, whose iterators go through what they are given only as they are themselves gone
//! through, and change none of it.

use super::{Known, TyCheck};
use crate::infer::call::iterator_over;
use crate::ty::{IterOf, Ty};

pub(super) const KNOWN: &[Known] = &[Known::call("itertools.chain", chain)];

/// `chain(*iterables)`: an iterator that gives the items of each iterable in turn (Library
/// Reference, `itertools.chain`), as `zip` gives them side by side. Nothing is changed; a list,
/// set or dict is read as the iterator is gone through (see [`crate::ty::ViewOf::Iterator`]).
/// One whose items are not known without running code not followed is handed on.
fn chain(this: &mut TyCheck<'_>, iterables: &[Ty]) -> Option<Ty> {
  let sources = iterables
    .iter()
    .map(|iterable| this.iterator_source_handed(iterable))
    .collect();
  Some(iterator_over(sources, IterOf::Chained))
}
