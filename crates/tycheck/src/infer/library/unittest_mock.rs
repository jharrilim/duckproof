//! `unittest.mock` (and the `mock` package, which has the same names).

use hir::{Expr, ExprId};

use super::TyCheck;
use crate::ty::Ty;

impl TyCheck<'_> {
  /// `mock.patch("pkg.module.name")`, `patch.object(module, "name")`, `setattr(module,
  /// "name", value)`: what the module has under the name is replaced, for a while at least.
  ///
  /// Recognised by the name it is called under, not by its stub: the `mock` package outside the
  /// standard library has the same `patch` and `patch.object`, and no stub. `setattr(module,
  /// "name", value)`, a builtin, does the same and is recognised with them.
  pub(in crate::infer) fn note_patch(&mut self, callee: ExprId, args: &[ExprId]) {
    let module = self.module;
    let name = match &module.exprs[callee] {
      Expr::Name(name) => name.as_str(),
      Expr::Attribute { attr, .. } => attr.as_str(),
      _ => return,
    };
    match (name, args) {
      ("patch", [target, ..]) => {
        if let Expr::Str(target) = &module.exprs[*target]
          && let Some((owner, attr)) = target.rsplit_once('.')
        {
          self.note_replaced(owner, attr);
        }
      }
      ("object" | "setattr", [owner, attr, ..]) => {
        if let Expr::Str(attr) = &module.exprs[*attr]
          && let Some(Ty::Module(owner)) = self.peek_name(*owner)
        {
          self.note_replaced(&owner, attr);
        }
      }
      _ => {}
    }
  }
}
