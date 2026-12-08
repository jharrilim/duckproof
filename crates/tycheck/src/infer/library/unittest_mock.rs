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
          self.patched(owner, attr);
        }
      }
      ("object" | "setattr", [owner, attr, ..]) => {
        if let Expr::Str(attr) = &module.exprs[*attr]
          && let Some(Ty::Module(owner)) = self.peek_name(*owner)
        {
          self.note_replaced(&owner, attr);
          // `setattr` gives the value, which is assigned as any other.
          if name == "object" {
            self.patched(&owner, attr);
          }
        }
      }
      _ => {}
    }
  }

  /// `owner.attr`, a module of the project's name, holds a mock while the patch is in force,
  /// and what it held after: what it holds is not known from here on.
  fn patched(&mut self, owner: &str, attr: &str) {
    let owner = if owner == "__main__" {
      self.index.name(self.current).to_string()
    } else {
      owner.to_string()
    };
    if let Some(module) = self.index.module(&owner)
      && self.scope.module_variable(module, attr).is_some()
    {
      self.scope.set_module_variable(module, attr, Ty::External);
    }
  }
}
