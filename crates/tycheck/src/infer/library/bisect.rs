//! `bisect`, whose functions are those of the C module `_bisect` (the `bisect` module's
//! `bisect` and `insort` are `bisect_right` and `insort_right`).

use super::{Known, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[
  Known::call("_bisect.bisect_left", |this, args| bisect(this, args, Side::Left)),
  Known::call("_bisect.bisect_right", |this, args| bisect(this, args, Side::Right)),
  Known::call("_bisect.insort_left", |this, args| insort(this, args, Side::Left)),
  Known::call("_bisect.insort_right", |this, args| insort(this, args, Side::Right)),
];

/// Where an item goes among those equal to it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
  Left,
  Right,
}

/// `bisect_left(a, x)` and `bisect_right(a, x)`, with `lo` and `hi` by position or not: where
/// `x` would go in `a`, an index found by comparing `x` with items of `a` by `<` alone, which
/// runs `__lt__` (or the reflected `__gt__`) of the two. Nothing is kept. The index is known where
/// the items are and each comparison made is. For a sequence other than a list or tuple, which is
/// asked for its items by its own methods, nothing is said here.
fn bisect(this: &mut TyCheck<'_>, args: &[Ty], side: Side) -> Option<Ty> {
  let [sequence, item, bounds @ ..] = args else {
    return None;
  };
  if bounds.len() > 2 || !this.sequence_bisected(sequence) {
    return None;
  }
  let at = this.bisected(sequence, item, bounds, side);
  Some(Ty::Int(at.and_then(|at| i64::try_from(at).ok())))
}

/// `insort_left(a, x)` and `insort_right(a, x)`: as [`bisect`], then `a.insert(i, x)`, which
/// for a list puts `x` in it. Known for a list; another sequence's `insert` is its own.
fn insort(this: &mut TyCheck<'_>, args: &[Ty], side: Side) -> Option<Ty> {
  let [list, item, bounds @ ..] = args else {
    return None;
  };
  if bounds.len() > 2 || !matches!(this.load(list), Ty::List(..)) {
    return None;
  }
  let at = this.bisected(list, item, bounds, side);
  this.insert_into_list(list, at, item);
  Some(Ty::None)
}

impl TyCheck<'_> {
  /// Whether `sequence` is one whose items `bisect` reads without running its methods: a
  /// list or a tuple.
  fn sequence_bisected(&self, sequence: &Ty) -> bool {
    matches!(sequence, Ty::Tuple(_)) || matches!(self.load(sequence), Ty::List(..))
  }

  /// The index `item` goes at in `sequence`, found as `bisect` finds it, by the same comparisons in
  /// the same order. Where one is not known, nor is the index, and any of them may have been made.
  fn bisected(&mut self, sequence: &Ty, item: &Ty, bounds: &[Ty], side: Side) -> Option<usize> {
    let found = self.bisect_known(sequence, item, bounds, side);
    if found.is_none() {
      self.bisect_compares(sequence, item, bounds);
    }
    found
  }

  fn bisect_known(&mut self, sequence: &Ty, item: &Ty, bounds: &[Ty], side: Side) -> Option<usize> {
    let items = self.items_of(sequence)?;
    let bound = |at: usize, otherwise: usize| match bounds.get(at) {
      None => Some(otherwise),
      Some(Ty::Int(Some(given))) => usize::try_from(*given).ok().filter(|given| *given <= items.len()),
      Some(_) => None,
    };
    let (mut low, mut high) = (bound(0, 0)?, bound(1, items.len())?);
    while low < high {
      let middle = low + (high - low) / 2;
      let before = match side {
        Side::Left => self.is_less(&items[middle], item)?,
        Side::Right => !self.is_less(item, &items[middle])?,
      };
      match before {
        true => low = middle + 1,
        false => high = middle,
      }
    }
    Some(low)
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
