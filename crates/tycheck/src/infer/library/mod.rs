//! What the checker knows about libraries beyond their type stubs, laid out as the libraries
//! are: one module here for each module of Python's, holding what is known of its functions and
//! classes. The evaluation asks the registry below, by the name a stub gives a function or class
//! (`functools.wraps`, `unittest.case.skipIf`), and has no special cases for named libraries of
//! its own.
//!
//! What a module here says is declared, not emulated: what a function does with its arguments
//! (returns one, keeps one, calls one, changes one), never a re-implementation of the library.
//! A function nothing is said of here is code not followed (see `infer/unseen.rs`): everything
//! it is handed escapes. What is said here can only be less than that.

mod functools;
mod threading;
mod unittest;

use super::TyCheck;
use crate::ty::Ty;

/// What a class of a library is to a class of the project built on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Base {
  /// `unittest.TestCase`: an outside base that does nothing to how the class's objects keep what
  /// is set on them. unittest runs the tests of a class built on it.
  TestCase,
  /// `threading.local`: an object of a thread's own, as any other on the thread that uses it.
  ThreadLocal,
}

/// A function of a library that makes something to call, a decorator usually
/// (`unittest.skipIf(condition, reason)`): what calling what it made does.
pub(super) struct Maker {
  /// How many arguments, all by position, the function itself takes in the forms known here.
  pub(super) takes: &'static [usize],
  /// What calling what it made, with the arguments it was made with and the one it is given,
  /// does and gives.
  pub(super) applied: fn(&mut TyCheck<'_>, &[Ty], Ty) -> Ty,
}

/// What is known of one function or class of a library, under the name its stub gives it.
pub(super) struct Known {
  pub(super) name: &'static str,
  pub(super) maker: Option<Maker>,
  pub(super) base: Option<Base>,
}

/// Everything known, module by module.
fn known() -> impl Iterator<Item = &'static Known> {
  functools::KNOWN
    .iter()
    .chain(threading::KNOWN)
    .chain(unittest::KNOWN)
}

fn lookup(name: &str) -> Option<&'static Known> {
  known().find(|known| known.name == name)
}

impl TyCheck<'_> {
  /// What library class `name` is to a class of the project built on it, if anything is known.
  pub(super) fn library_base(&self, name: &str) -> Option<Base> {
    lookup(name)?.base
  }

  /// Whether calling library function `name` with `given` positional arguments makes something
  /// whose call is known here.
  pub(super) fn library_makes(&self, name: &str, given: usize) -> bool {
    lookup(name)
      .and_then(|known| known.maker.as_ref())
      .is_some_and(|maker| maker.takes.contains(&given))
  }

  /// Calls what library function `name` made with `made_with` (see
  /// [`TyCheck::library_makes`]), with `applied_to`.
  pub(super) fn library_applied(&mut self, name: &str, made_with: &[Ty], applied_to: Ty) -> Ty {
    match lookup(name).and_then(|known| known.maker.as_ref()) {
      Some(maker) => (maker.applied)(self, made_with, applied_to),
      None => {
        self.escape(&applied_to);
        Ty::External
      }
    }
  }

  /// A library keeps `value` where code not followed can get at it, to call or change later.
  pub(super) fn keep(&mut self, value: &Ty) {
    self.escape(value);
  }
}
