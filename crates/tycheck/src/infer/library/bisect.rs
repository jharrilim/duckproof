//! `bisect`, whose functions are those of the C module `_bisect` (the `bisect` module's
//! `bisect` and `insort` are `bisect_right` and `insort_right`).

use super::{Known, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[
  Known::call("_bisect.bisect_left", bisect),
  Known::call("_bisect.bisect_right", bisect),
  Known::call("_bisect.insort_left", insort),
  Known::call("_bisect.insort_right", insort),
];

/// `bisect_left(a, x)` and `bisect_right(a, x)`, with `lo` and `hi` by position or not: where
/// `x` would go in `a`, an index found by comparing `x` with items of `a` by `<` alone, which
/// runs `__lt__` (or the reflected `__gt__`) of the two. Nothing is kept. Known for a list or
/// tuple; for another sequence, which is asked for its items by its own methods, nothing is
/// said here.
fn bisect(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [sequence, item, bounds @ ..] = args else {
    return None;
  };
  if bounds.len() > 2 || !this.sequence_bisected(sequence) {
    return None;
  }
  this.bisect_compares(sequence, item, bounds);
  Some(Ty::Int(None))
}

/// `insort_left(a, x)` and `insort_right(a, x)`: as [`bisect`], then `a.insert(i, x)`, which
/// for a list puts `x` in it. Known for a list; another sequence's `insert` is its own.
fn insort(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [list, item, bounds @ ..] = args else {
    return None;
  };
  if bounds.len() > 2 || !matches!(this.load(list), Ty::List(..)) {
    return None;
  }
  this.bisect_compares(list, item, bounds);
  this.insert_into_list(list, item);
  Some(Ty::None)
}

impl TyCheck<'_> {
  /// Whether `sequence` is one whose items `bisect` reads without running its methods: a
  /// list or a tuple.
  fn sequence_bisected(&self, sequence: &Ty) -> bool {
    matches!(sequence, Ty::Tuple(_)) || matches!(self.load(sequence), Ty::List(..))
  }

  /// What finding where `item` goes in `sequence` runs: `<` between it and the items, and
  /// `__index__` of bounds that are not numbers.
  fn bisect_compares(&mut self, sequence: &Ty, item: &Ty, bounds: &[Ty]) {
    const ORDERING: &[&str] = &["__lt__", "__gt__"];
    self.compared_through(sequence, ORDERING);
    self.compared_through(item, ORDERING);
    for bound in bounds {
      if !matches!(bound, Ty::Int(_) | Ty::Bool(_) | Ty::None) {
        self.used_through(bound, &["__index__"]);
      }
    }
  }
}
