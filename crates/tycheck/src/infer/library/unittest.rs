//! `unittest` (its classes and decorators; running a module's tests is `infer/unittest.rs`).

use super::{Base, Known, Maker, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[
  Known {
    name: "unittest.case.TestCase",
    maker: None,
    base: Some(Base::TestCase),
  },
  Known {
    name: "unittest.case.skip",
    maker: Some(Maker {
      takes: &[1],
      applied: skip,
    }),
    base: None,
  },
  Known {
    name: "unittest.case.skipIf",
    maker: Some(Maker {
      takes: &[2],
      applied: skip_if,
    }),
    base: None,
  },
  Known {
    name: "unittest.case.skipUnless",
    maker: Some(Maker {
      takes: &[2],
      applied: skip_unless,
    }),
    base: None,
  },
];

/// `unittest.skip(reason)(item)`.
fn skip(this: &mut TyCheck<'_>, _: &[Ty], item: Ty) -> Ty {
  skipped(this, Some(true), item)
}

/// `unittest.skipIf(condition, reason)(item)`: skipped if `condition` is true.
fn skip_if(this: &mut TyCheck<'_>, made_with: &[Ty], item: Ty) -> Ty {
  let skips = made_with
    .first()
    .and_then(|condition| this.truthiness_of(condition));
  skipped(this, skips, item)
}

/// `unittest.skipUnless(condition, reason)(item)`: skipped if `condition` is false.
fn skip_unless(this: &mut TyCheck<'_>, made_with: &[Ty], item: Ty) -> Ty {
  let skips = made_with
    .first()
    .and_then(|condition| this.truthiness_of(condition))
    .map(|holds| !holds);
  skipped(this, skips, item)
}

/// What unittest's skip decorators make of `item`, skipped or not as `skips` says (if known).
/// Not skipped, it is `item` itself. Skipped, a class is marked so and is still itself; a
/// function is replaced by one that raises `SkipTest` when called, which keeps the function.
/// None of them calls anything.
fn skipped(this: &mut TyCheck<'_>, skips: Option<bool>, item: Ty) -> Ty {
  match (skips, &item) {
    (Some(false), _) => item,
    (_, Ty::Class { id, .. }) => {
      if skips == Some(true) {
        this.classes[*id].skipped = true;
      }
      item
    }
    _ => {
      this.keep(&item);
      Ty::External
    }
  }
}
