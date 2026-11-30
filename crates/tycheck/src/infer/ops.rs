//! Binary operators, folding when both operands have known values.

use diagnostics::TextRange;
use hir::BinaryOp;

use super::TyCheck;
use crate::ty::Ty;

fn as_float(ty: &Ty) -> Option<Option<f64>> {
  match ty {
    Ty::Int(value) => Some(value.map(|v| v as f64)),
    Ty::Float(value) => Some(*value),
    _ => None,
  }
}

impl TyCheck<'_> {
  pub(super) fn infer_binary(&mut self, op: BinaryOp, lhs: &Ty, rhs: &Ty, span: TextRange) -> Ty {
    match (lhs, rhs) {
      (Ty::Unknown | Ty::Error, _) | (_, Ty::Unknown | Ty::Error) => Ty::Unknown,

      (Ty::Int(a), Ty::Int(b)) if op != BinaryOp::Div => {
        let folded = a.zip(*b).and_then(|(a, b)| match op {
          BinaryOp::Add => a.checked_add(b),
          BinaryOp::Sub => a.checked_sub(b),
          BinaryOp::Mul => a.checked_mul(b),
          BinaryOp::Div => unreachable!(),
        });
        Ty::Int(folded)
      }

      (Ty::Int(_) | Ty::Float(_), Ty::Int(_) | Ty::Float(_)) => {
        let (a, b) = (as_float(lhs).unwrap(), as_float(rhs).unwrap());
        if op == BinaryOp::Div && b == Some(0.0) {
          self.error(
            "type::division-by-zero",
            "division by zero".to_string(),
            span,
          );
          return Ty::Error;
        }
        Ty::Float(a.zip(b).map(|(a, b)| match op {
          BinaryOp::Add => a + b,
          BinaryOp::Sub => a - b,
          BinaryOp::Mul => a * b,
          BinaryOp::Div => a / b,
        }))
      }

      (Ty::Str(a), Ty::Str(b)) if op == BinaryOp::Add => {
        Ty::Str(a.as_ref().zip(b.as_ref()).map(|(a, b)| format!("{a}{b}")))
      }
      (Ty::Str(_), Ty::Int(_)) | (Ty::Int(_), Ty::Str(_)) if op == BinaryOp::Mul => Ty::Str(None),

      (Ty::Str(_), Ty::Str(_) | Ty::Int(_) | Ty::Float(_))
      | (Ty::Int(_) | Ty::Float(_), Ty::Str(_)) => {
        self.error(
          "type::unsupported-operand",
          format!(
            "unsupported operand types for `{}`: `{lhs}` and `{rhs}`",
            op.symbol()
          ),
          span,
        );
        Ty::Error
      }

      // TODO: bool arithmetic, operator dunders on instances, operator constraints on ducks.
      _ => Ty::Unknown,
    }
  }
}
