//! `unittest` (its classes and decorators; running a module's tests is `infer/unittest.rs`).

use super::{Base, Known, Maker, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[
  Known::base("unittest.case.TestCase", Base::TestCase),
  Known::maker(
    "unittest.case.skip",
    Maker {
      takes: &[1],
      keywords: false,
      applied: |this, made_with, applied| match applied {
        [one] => Some(skip(this, made_with, one.clone())),
        _ => None,
      },
    },
  ),
  Known::maker(
    "unittest.case.skipIf",
    Maker {
      takes: &[2],
      keywords: false,
      applied: |this, made_with, applied| match applied {
        [one] => Some(skip_if(this, made_with, one.clone())),
        _ => None,
      },
    },
  ),
  Known::maker(
    "unittest.case.skipUnless",
    Maker {
      takes: &[2],
      keywords: false,
      applied: |this, made_with, applied| match applied {
        [one] => Some(skip_unless(this, made_with, one.clone())),
        _ => None,
      },
    },
  ),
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

/// unittest runs the methods of a test class (one built on `TestCase`) once every module has
/// been imported, when it collects and runs the tests: handed one, or the class, it does not run
/// it before then.
pub(super) fn runs_after_import(this: &TyCheck<'_>, func: usize) -> bool {
  this.functions[func]
    .class
    .is_some_and(|class| this.classes[class].test_case.is_some())
}
