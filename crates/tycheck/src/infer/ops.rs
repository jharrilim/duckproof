//! Operators, folding when the operands have known values.

use diagnostics::TextRange;
use std::cmp::Ordering;

use hir::{BinaryOp, CompareOp, UnaryOp};

use super::TyCheck;
use crate::ty::Ty;

fn as_float(ty: &Ty) -> Option<Option<f64>> {
  match ty {
    // Beyond 2^53 a float cannot hold every integer, so the value is not known exactly.
    Ty::Int(value) => Some(
      value
        .filter(|v| v.unsigned_abs() <= 1 << 53)
        .map(|v| v as f64),
    ),
    Ty::Float(value) => Some(*value),
    _ => None,
  }
}

fn ordering(lhs: &Ty, rhs: &Ty) -> Option<Ordering> {
  match (lhs, rhs) {
    (Ty::Int(Some(a)), Ty::Int(Some(b))) => Some(a.cmp(b)),
    (Ty::Str(Some(a)), Ty::Str(Some(b))) => Some(a.cmp(b)),
    (Ty::Bool(Some(a)), Ty::Bool(Some(b))) => Some(a.cmp(b)),
    (Ty::Int(_) | Ty::Float(_), Ty::Int(_) | Ty::Float(_)) => {
      as_float(lhs)??.partial_cmp(&as_float(rhs)??)
    }
    _ => None,
  }
}

pub(super) fn infer_unary(op: UnaryOp, operand: &Ty) -> Ty {
  match (op, operand) {
    (UnaryOp::Not, _) => Ty::Bool(operand.truthiness().map(|truth| !truth)),
    (UnaryOp::Neg, Ty::Int(value)) => Ty::Int(value.and_then(i64::checked_neg)),
    (UnaryOp::Neg, Ty::Float(value)) => Ty::Float(value.map(|value| -value)),
    (UnaryOp::Neg, _) => Ty::External,
  }
}

/// Comparisons are always `bool` here; `__eq__` and friends returning something else are not
/// modelled.
pub(super) fn infer_compare(op: CompareOp, lhs: &Ty, rhs: &Ty) -> Ty {
  let against_none = matches!(lhs, Ty::None) || matches!(rhs, Ty::None);
  let known = match op {
    CompareOp::Eq | CompareOp::NotEq | CompareOp::Is | CompareOp::IsNot if against_none => {
      let other = if matches!(lhs, Ty::None) { rhs } else { lhs };
      other.is_none()
    }
    // `True` and `False` are one object each, as `None` is.
    CompareOp::Is | CompareOp::IsNot => match (lhs, rhs) {
      (Ty::Bool(Some(singleton)), other) | (other, Ty::Bool(Some(singleton))) => {
        is_bool(*singleton, other)
      }
      // Identity of anything else is not tracked.
      _ => None,
    },
    CompareOp::Eq | CompareOp::NotEq => ordering(lhs, rhs).map(Ordering::is_eq),
    CompareOp::Lt => ordering(lhs, rhs).map(Ordering::is_lt),
    CompareOp::LtE => ordering(lhs, rhs).map(Ordering::is_le),
    CompareOp::Gt => ordering(lhs, rhs).map(Ordering::is_gt),
    CompareOp::GtE => ordering(lhs, rhs).map(Ordering::is_ge),
  };
  let negated = matches!(op, CompareOp::NotEq | CompareOp::IsNot);
  Ty::Bool(known.map(|known| known != negated))
}

/// Whether a value of type `ty` is the bool `singleton`, when that is certain either way.
fn is_bool(singleton: bool, ty: &Ty) -> Option<bool> {
  match ty {
    Ty::Bool(value) => value.map(|value| value == singleton),
    Ty::Union(members) => {
      let first = is_bool(singleton, members.first()?)?;
      members
        .iter()
        .all(|member| is_bool(singleton, member) == Some(first))
        .then_some(first)
    }
    // Not a bool at all.
    Ty::Int(_)
    | Ty::Float(_)
    | Ty::Str(_)
    | Ty::None
    | Ty::Function { .. }
    | Ty::Class { .. }
    | Ty::Ref(_)
    | Ty::Instance { .. }
    | Ty::BoundMethod { .. }
    | Ty::List(_, _)
    | Ty::Tuple(_)
    | Ty::Set(_)
    | Ty::Dict { .. }
    | Ty::Module(_) => Some(false),
    _ => None,
  }
}

/// The method that answers `lhs op rhs` on the left operand, and the one tried on the right
/// operand if that does not.
pub(super) fn binary_methods(op: BinaryOp) -> (&'static str, &'static str) {
  match op {
    BinaryOp::Add => ("__add__", "__radd__"),
    BinaryOp::Sub => ("__sub__", "__rsub__"),
    BinaryOp::Mul => ("__mul__", "__rmul__"),
    BinaryOp::Div => ("__truediv__", "__rtruediv__"),
    BinaryOp::Mod => ("__mod__", "__rmod__"),
    BinaryOp::BitOr => ("__or__", "__ror__"),
  }
}

/// [`binary_methods`] for an ordering comparison; `None` for the others.
pub(super) fn ordering_methods(op: CompareOp) -> Option<(&'static str, &'static str)> {
  match op {
    CompareOp::Lt => Some(("__lt__", "__gt__")),
    CompareOp::LtE => Some(("__le__", "__ge__")),
    CompareOp::Gt => Some(("__gt__", "__lt__")),
    CompareOp::GtE => Some(("__ge__", "__le__")),
    CompareOp::Eq | CompareOp::NotEq | CompareOp::Is | CompareOp::IsNot => None,
  }
}

/// The longest string whose value is kept.
const MAX_STRING_VALUE: usize = 4096;

impl TyCheck<'_> {
  /// Whether `string % formatted` is answered by the string, not by `formatted`'s `__rmod__`:
  /// it is, unless `formatted` may be a string of a class of its own.
  pub(super) fn formats_as_str(&self, formatted: &Ty) -> bool {
    match formatted {
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::Str(_)
      | Ty::None
      | Ty::Tuple(_)
      | Ty::List(_, _)
      | Ty::Dict { .. }
      | Ty::Set(_) => true,
      Ty::Instance { class, .. } => {
        !self.is_opaque(*class)
          && !self.classes[*class]
            .mro
            .iter()
            .any(|base| self.classes[*base].outside)
      }
      _ => false,
    }
  }

  pub(super) fn infer_binary(&mut self, op: BinaryOp, lhs: &Ty, rhs: &Ty, span: TextRange) -> Ty {
    // A value that may be several things: the result is whatever each of them gives. An operand
    // that only fails as one of them is not reported.
    for (union, is_lhs) in [(lhs, true), (rhs, false)] {
      if let Ty::Union(members) = union {
        self.quiet += 1;
        let results: Vec<Ty> = members
          .iter()
          .map(|member| match is_lhs {
            true => self.infer_binary(op, member, rhs, span),
            false => self.infer_binary(op, lhs, member, span),
          })
          .collect();
        self.quiet -= 1;
        return Ty::union(results);
      }
    }
    let (held_lhs, held_rhs) = (self.load(lhs), self.load(rhs));
    match (&held_lhs, &held_rhs) {
      (Ty::External | Ty::Error, _) | (_, Ty::External | Ty::Error) => Ty::External,
      _ if op == BinaryOp::BitOr => self.infer_or(lhs, rhs, &held_lhs, &held_rhs),

      (Ty::Int(_), Ty::Int(Some(0))) if op == BinaryOp::Mod && !self.literal_divisor => {
        self.error(
          "type::division-by-zero",
          "integer modulo by zero".to_string(),
          span,
        );
        Ty::Error
      }
      (Ty::Int(a), Ty::Int(b)) if op != BinaryOp::Div => {
        let folded = a.zip(*b).and_then(|(a, b)| match op {
          BinaryOp::Add => a.checked_add(b),
          BinaryOp::Sub => a.checked_sub(b),
          BinaryOp::Mul => a.checked_mul(b),
          // Python's remainder has the sign of the divisor.
          BinaryOp::Mod => a.checked_rem(b).map(|r| {
            if r != 0 && (r < 0) != (b < 0) {
              r + b
            } else {
              r
            }
          }),
          BinaryOp::Div | BinaryOp::BitOr => unreachable!(),
        });
        Ty::Int(folded)
      }

      (Ty::Int(_) | Ty::Float(_), Ty::Int(_) | Ty::Float(_)) => {
        let (a, b) = (as_float(&held_lhs).unwrap(), as_float(&held_rhs).unwrap());
        // Not `1 / 0` written out, which nobody writes but to raise.
        if matches!(op, BinaryOp::Div | BinaryOp::Mod) && b == Some(0.0) && !self.literal_divisor {
          let message = match op {
            BinaryOp::Mod => "float modulo",
            _ => "division by zero",
          };
          self.error("type::division-by-zero", message.to_string(), span);
          return Ty::Error;
        }
        Ty::Float(a.zip(b).map(|(a, b)| match op {
          BinaryOp::Add => a + b,
          BinaryOp::Sub => a - b,
          BinaryOp::Mul => a * b,
          BinaryOp::Div => a / b,
          BinaryOp::BitOr => unreachable!(),
          // With the sign of the divisor, as Python's is.
          BinaryOp::Mod => {
            let r = a % b;
            if r != 0.0 && (r < 0.0) != (b < 0.0) {
              r + b
            } else {
              r
            }
          }
        }))
      }

      (Ty::Str(a), Ty::Str(b)) if op == BinaryOp::Add => {
        // A string that keeps being added to itself doubles each time; past a length nobody
        // writes out, it is just a string.
        let joined = a
          .as_ref()
          .zip(b.as_ref())
          .and_then(|(a, b)| (a.len() + b.len() <= MAX_STRING_VALUE).then(|| format!("{a}{b}")));
        Ty::Str(joined)
      }
      (Ty::Str(_), Ty::Int(_)) | (Ty::Int(_), Ty::Str(_)) if op == BinaryOp::Mul => Ty::Str(None),
      // A string formatted with values: a string, unless what it is formatted with is a
      // string of a class that answers `%` itself. Each value is shown as the format says,
      // through its `__str__`, `__repr__` or `__int__`. Formatting with the wrong values
      // raises, which is not checked.
      (Ty::Str(_), formatted) if op == BinaryOp::Mod && self.formats_as_str(formatted) => {
        self.used_through(rhs, super::FORMATTING);
        Ty::Str(None)
      }

      // A new collection holding the same elements.
      (Ty::List(a, mine), Ty::List(b, theirs)) if op == BinaryOp::Add => {
        let elements = Ty::union([(**a).clone(), (**b).clone()]);
        let items = mine
          .as_ref()
          .zip(theirs.as_ref())
          .and_then(|(mine, theirs)| {
            let items: Vec<Ty> = mine.iter().chain(theirs.iter()).cloned().collect();
            Ty::trackable(&items).then(|| Box::new(items))
          });
        self.alloc(Ty::List(Box::new(elements), items))
      }
      (Ty::List(elements, _), Ty::Int(count)) | (Ty::Int(count), Ty::List(elements, _))
        if op == BinaryOp::Mul =>
      {
        // Repeated no times, it is empty.
        let elements = match count {
          Some(count) if *count <= 0 => Box::new(Ty::Never),
          _ => elements.clone(),
        };
        self.alloc(Ty::List(elements, None))
      }
      (Ty::Tuple(a), Ty::Tuple(b)) if op == BinaryOp::Add => {
        Ty::Tuple(a.iter().chain(b).cloned().collect())
      }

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

      // TODO: bool arithmetic, operator constraints on ducks.
      _ => {
        // The result may hold what the operands hold (`tuple * 2`), without saying so.
        self.forget_held(lhs);
        self.forget_held(rhs);
        Ty::External
      }
    }
  }

  /// `lhs | rhs`, the operands held as `held_lhs` and `held_rhs`, where neither has a method
  /// for it of the project's: the union of two sets or dicts, or the bits of two numbers.
  /// Anything else is not known, and nothing is claimed about it.
  fn infer_or(&mut self, lhs: &Ty, rhs: &Ty, held_lhs: &Ty, held_rhs: &Ty) -> Ty {
    match (held_lhs, held_rhs) {
      (Ty::Bool(a), Ty::Bool(b)) => Ty::Bool(a.zip(*b).map(|(a, b)| a | b)),
      (Ty::Int(a), Ty::Int(b)) => Ty::Int(a.zip(*b).map(|(a, b)| a | b)),
      (Ty::Int(_) | Ty::Bool(_), Ty::Int(_) | Ty::Bool(_)) => Ty::Int(None),
      (Ty::Set(a), Ty::Set(b)) => {
        let elements = match (a.key_names(), b.key_names()) {
          (Some(mine), Some(theirs)) => Ty::exact_strings(mine.into_iter().chain(theirs)),
          _ => Ty::union([(**a).clone(), (**b).clone()]),
        };
        self.alloc(Ty::Set(Box::new(elements)))
      }
      (
        Ty::Dict {
          key,
          value,
          entries,
        },
        Ty::Dict {
          key: k,
          value: v,
          entries: e,
        },
      ) => {
        let merged = Ty::Dict {
          key: Box::new(Ty::union([(**key).clone(), (**k).clone()])),
          value: Box::new(Ty::union([(**value).clone(), (**v).clone()])),
          entries: super::collections::updated_entries(entries.as_deref(), e.as_deref()),
        };
        self.alloc(merged)
      }
      _ => {
        self.forget_held(lhs);
        self.forget_held(rhs);
        Ty::External
      }
    }
  }
}
