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

mod abc;
mod atexit;
mod bisect;
pub(super) mod builtins;
mod collections;
mod copy;
mod dataclasses;
mod functools;
pub(super) mod importlib;
mod inspect;
mod itertools;
mod refuses;
pub(super) mod refuses_none;
pub(super) mod sys;
mod threading;
mod typing;
mod unittest;
mod unittest_mock;
mod weakref;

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
  /// `typing.Generic`: what it has is `__dunder__` names alone, for subscripting the class.
  Generic,
}

/// A function of a library that makes something to call, a decorator usually
/// (`unittest.skipIf(condition, reason)`): what calling what it made does.
pub(super) struct Maker {
  /// How many arguments, all by position, the function itself takes in the forms known here.
  pub(super) takes: &'static [usize],
  /// It may also be given keyword arguments, which say nothing of what calling what it makes
  /// does.
  pub(super) keywords: bool,
  /// What calling what it made, with the arguments it was made with and those it is given by
  /// position, does and gives; `None`, having done nothing, for a call in a form not declared.
  pub(super) applied: fn(&mut TyCheck<'_>, &[Ty], &[Ty]) -> Option<Ty>,
}

/// What calling a function of a library with these positional arguments does and gives; `None`
/// for a call this says nothing of, which is checked against the function's stub as any other.
type Call = fn(&mut TyCheck<'_>, &[Ty]) -> Option<Ty>;

/// What is known of one function or class of a library, under the name its stub gives it.
pub(super) struct Known {
  pub(super) name: &'static str,
  pub(super) call: Option<Call>,
  pub(super) maker: Option<Maker>,
  pub(super) base: Option<Base>,
  /// Its call takes arguments given by keyword that leave parameters before them not given:
  /// each of those is `Ty::Absent`. Otherwise such a call is said nothing of.
  pub(super) gaps: bool,
}

impl Known {
  /// What calling function `name` does.
  pub(super) const fn call(name: &'static str, call: Call) -> Known {
    Known {
      name,
      call: Some(call),
      maker: None,
      base: None,
      gaps: false,
    }
  }

  /// What calling function `name` does, where a parameter not given is `Ty::Absent` (see
  /// [`Known::gaps`]).
  pub(super) const fn call_with_gaps(name: &'static str, call: Call) -> Known {
    Known {
      name,
      call: Some(call),
      maker: None,
      base: None,
      gaps: true,
    }
  }

  /// What calling what function `name` makes does.
  pub(super) const fn maker(name: &'static str, maker: Maker) -> Known {
    Known {
      name,
      call: None,
      maker: Some(maker),
      base: None,
      gaps: false,
    }
  }

  /// What class `name` is as a base.
  pub(super) const fn base(name: &'static str, base: Base) -> Known {
    Known {
      name,
      call: None,
      maker: None,
      base: Some(base),
      gaps: false,
    }
  }
}

/// Everything known, module by module.
fn known() -> impl Iterator<Item = &'static Known> {
  abc::KNOWN
    .iter()
    .chain(atexit::KNOWN)
    .chain(bisect::KNOWN)
    .chain(collections::KNOWN)
    .chain(copy::KNOWN)
    .chain(dataclasses::KNOWN)
    .chain(functools::KNOWN)
    .chain(inspect::KNOWN)
    .chain(itertools::KNOWN)
    .chain(threading::KNOWN)
    .chain(typing::KNOWN)
    .chain(unittest::KNOWN)
    .chain(weakref::KNOWN)
}

/// What a decorator gives that hands back the function of the project's it is given, having set
/// `attr` on it to `True`. `None` for anything else handed to it.
fn marked(this: &mut TyCheck<'_>, args: &[Ty], attr: &str) -> Option<Ty> {
  let [function @ Ty::Function { .. }] = args else {
    return None;
  };
  if let Some(dict) = TyCheck::function_dict(function) {
    this.assign_item_into(&Ty::Ref(dict), Ty::Str(Some(attr.into())), Ty::Bool(Some(true)));
  }
  Some(function.clone())
}

fn lookup(name: &str) -> Option<&'static Known> {
  known().find(|known| known.name == name)
}

impl TyCheck<'_> {
  /// Whether the library that runs function `func`, if code not followed is handed it, runs it
  /// only once every module has been imported, rather than at any time from then on.
  pub(in crate::infer) fn runs_after_import(&self, func: usize) -> bool {
    unittest::runs_after_import(self, func)
  }

  /// What library class `name` is to a class of the project built on it, if anything is known.
  pub(super) fn library_base(&self, name: &str) -> Option<Base> {
    lookup(name)?.base
  }

  /// What calling library function `name` with positional arguments `args` does and gives, if
  /// that is known beyond its stub.
  pub(super) fn library_call(&mut self, name: &str, args: &[Ty]) -> Option<Ty> {
    let known = lookup(name)?;
    if !known.gaps && args.contains(&Ty::Absent) {
      return None;
    }
    let call = known.call?;
    call(self, args)
  }

  /// Whether calling library function `name` with `given` positional arguments, and keyword
  /// arguments if `keywords`, makes something whose call is known here.
  pub(super) fn library_makes(&self, name: &str, given: usize, keywords: bool) -> bool {
    lookup(name)
      .and_then(|known| known.maker.as_ref())
      .is_some_and(|maker| maker.takes.contains(&given) && (maker.keywords || !keywords))
  }

  /// Calls what library function `name` made with `made_with` (see
  /// [`TyCheck::library_makes`]), with `applied` by position: what it gives, or `None`, having
  /// done nothing, where that is not declared.
  pub(super) fn library_applied(&mut self, name: &str, made_with: &[Ty], applied: &[Ty]) -> Option<Ty> {
    let maker = lookup(name).and_then(|known| known.maker.as_ref())?;
    (maker.applied)(self, made_with, applied)
  }

  /// A library keeps `value` where code not followed can get at it, to call or change later.
  pub(super) fn keep(&mut self, value: &Ty) {
    self.escape(value);
  }
}
