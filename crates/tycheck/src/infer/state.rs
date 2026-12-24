//! Changing what the checker keeps for the length of one piece of work.
//!
//! What a piece of work runs in (nothing reported, inside a condition, a flag for the expression
//! being inferred) is put back once it is done, however it ends: `work` is a closure, so that a
//! `return` or a `?` in it leaves the closure and not what puts the state back.

use super::TyCheck;

impl TyCheck<'_> {
  /// Runs `work` with `field` holding `value`, and puts back what it held. What `work` gives, and
  /// what it left in the field.
  pub(super) fn with<F, T>(
    &mut self,
    field: impl Fn(&mut Self) -> &mut F,
    value: F,
    work: impl FnOnce(&mut Self) -> T,
  ) -> (T, F) {
    let outer = std::mem::replace(field(self), value);
    let result = work(self);
    let left = std::mem::replace(field(self), outer);
    (result, left)
  }

  /// Runs `work` without reporting what it finds: a later pass will, or it is no failure of the
  /// program.
  pub(super) fn quietly<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
    self.quietly_if(true, work)
  }

  /// [`Self::quietly`], if `quiet`.
  pub(super) fn quietly_if<T>(&mut self, quiet: bool, work: impl FnOnce(&mut Self) -> T) -> T {
    self.quiet += u32::from(quiet);
    let result = work(self);
    self.quiet -= u32::from(quiet);
    result
  }

  /// Runs `work`, which the program may not reach: what fails in it is not certain to.
  pub(super) fn in_condition<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
    self.in_condition_if(true, work)
  }

  /// [`Self::in_condition`], if `conditional`.
  pub(super) fn in_condition_if<T>(&mut self, conditional: bool, work: impl FnOnce(&mut Self) -> T) -> T {
    self.conditional += u32::from(conditional);
    let result = work(self);
    self.conditional -= u32::from(conditional);
    result
  }

  /// Runs `work` apart from what was worked out before it: what it gives, and whether that relied on
  /// an annotation (see [`TyCheck::relied_on_declared`]). It is for the caller to say whether what
  /// is being inferred does too.
  pub(super) fn relying_apart<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> (T, bool) {
    self.with(|this| this.relied_on_declared.get_mut(), false, work)
  }
}
