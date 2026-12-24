//! Operators, folding when the operands have known values.

use diagnostics::{Rule, TextRange};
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

/// `items` as sorting leaves them (Library Reference, `sorted`), those equal as they were: where each
/// compares with each as [`ordering`] says.
pub(super) fn in_order(mut items: Vec<Ty>) -> Option<Vec<Ty>> {
  for (at, item) in items.iter().enumerate() {
    if !items[at + 1..].iter().all(|other| ordering(item, other).is_some()) {
      return None;
    }
  }
  items.sort_by(|a, b| ordering(a, b).unwrap_or(Ordering::Equal));
  Some(items)
}

/// How two known values compare (6.10.1): numbers and strings by value, tuples by the first items
/// that differ, or else by length.
pub(super) fn ordering(lhs: &Ty, rhs: &Ty) -> Option<Ordering> {
  match (lhs, rhs) {
    (Ty::Tuple(a), Ty::Tuple(b)) => {
      for (a, b) in a.iter().zip(b) {
        match ordering(a, b)? {
          Ordering::Equal => {}
          differs => return Some(differs),
        }
      }
      Some(a.len().cmp(&b.len()))
    }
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
  // `bool` is an `int`: `-True` is `-1`, `~True` is `-2`.
  let operand = match operand {
    Ty::Bool(value) if op != UnaryOp::Not => &Ty::Int(value.map(i64::from)),
    operand => operand,
  };
  match (op, operand) {
    (UnaryOp::Not, _) => Ty::Bool(operand.truthiness().map(|truth| !truth)),
    (UnaryOp::Neg, Ty::Int(value)) => Ty::Int(value.and_then(i64::checked_neg)),
    (UnaryOp::Neg, Ty::Float(value)) => Ty::Float(value.map(|value| -value)),
    (UnaryOp::Pos, Ty::Int(_) | Ty::Float(_)) => operand.clone(),
    // The bits of the number inverted: `-n - 1`.
    (UnaryOp::Invert, Ty::Int(value)) => Ty::Int(value.map(|value| !value)),
    (UnaryOp::Neg | UnaryOp::Pos | UnaryOp::Invert, _) => Ty::External,
  }
}

/// Whether Python certainly refuses unary `op` on `operand`, a value of a builtin type that has
/// no method for it: `~` on a float or string, `-` or `+` on a string, any of them on `None`.
pub(super) fn refuses_unary(op: UnaryOp, operand: &Ty) -> bool {
  match (op, operand) {
    (UnaryOp::Not, _) => false,
    (_, Ty::Str(_) | Ty::StrAround(_) | Ty::None) => true,
    (UnaryOp::Invert, Ty::Float(_)) => true,
    _ => false,
  }
}

/// Whether `ty` is a value of a builtin type whose operator methods take no `None`: a number,
/// string, `bool`, `None`, a tuple, list, set or dict.
fn builtin_value(ty: &Ty) -> bool {
  matches!(
    ty,
    Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_)
      | Ty::StrAround(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::List(..)
      | Ty::Set(_)
      | Ty::Dict { .. }
  )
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
    // A module is the one object `sys.modules` holds under its name, whichever name reaches
    // it, and is equal only to itself (5.3.1). (A name given something else in `sys.modules`
    // is read as `Unknown`.)
    CompareOp::Is | CompareOp::IsNot | CompareOp::Eq | CompareOp::NotEq
      if let (Ty::Module(a), Ty::Module(b)) = (lhs, rhs) =>
    {
      Some(a == b)
    }
    // `True` and `False` are one object each, as `None` is.
    CompareOp::Is | CompareOp::IsNot => match (lhs, rhs) {
      (Ty::Bool(Some(singleton)), other) | (other, Ty::Bool(Some(singleton))) => {
        is_bool(*singleton, other)
      }
      // An object made by `object()` (a sentinel) is no value of another kind.
      (a, b)
        if (plain_object(a) && never_plain_object(b)) || (plain_object(b) && never_plain_object(a)) =>
      {
        Some(false)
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

/// An object of `object` itself, made by calling it: a sentinel.
fn plain_object(ty: &Ty) -> bool {
  matches!(ty, Ty::StubInstance(stub, _) if &*stub.name == "builtins.object")
}

/// A value that is certainly not an object of `object` itself: a string, number, `bool` or
/// `None`, a function or class, a tuple or `range`, an object in the store (a list, set, dict or
/// object of the project), or an object of another class of the standard library.
fn never_plain_object(ty: &Ty) -> bool {
  match ty {
    Ty::Str(_) | Ty::StrAround(_)
    | Ty::Int(_)
    | Ty::Float(_)
    | Ty::Bool(_)
    | Ty::None
    | Ty::Function { .. }
    | Ty::BoundMethod { .. }
    | Ty::Class { .. }
    | Ty::Tuple(_)
    | Ty::TupleOf(_)
    | Ty::Range(_)
    | Ty::Ref(_) => true,
    Ty::StubInstance(stub, _) => &*stub.name != "builtins.object",
    Ty::Union(members) => members.iter().all(never_plain_object),
    _ => false,
  }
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
    | Ty::Str(_) | Ty::StrAround(_)
    | Ty::None
    | Ty::Function { .. }
    | Ty::Class { .. }
    | Ty::Ref(_)
    | Ty::Instance { .. }
    | Ty::BoundMethod { .. }
    | Ty::List(_, _)
    | Ty::Tuple(_)
    | Ty::TupleOf(_)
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
    BinaryOp::FloorDiv => ("__floordiv__", "__rfloordiv__"),
    BinaryOp::Pow => ("__pow__", "__rpow__"),
    BinaryOp::BitAnd => ("__and__", "__rand__"),
    BinaryOp::BitXor => ("__xor__", "__rxor__"),
    BinaryOp::LShift => ("__lshift__", "__rlshift__"),
    BinaryOp::RShift => ("__rshift__", "__rrshift__"),
    BinaryOp::MatMul => ("__matmul__", "__rmatmul__"),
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
pub(super) const MAX_STRING_VALUE: usize = 4096;

impl TyCheck<'_> {
  /// Whether `string % formatted` is answered by the string, not by `formatted`'s `__rmod__`:
  /// it is, unless `formatted` may be a string of a class of its own.
  pub(super) fn formats_as_str(&self, formatted: &Ty) -> bool {
    match formatted {
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::None
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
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
        let results = members.iter().map(|member| match is_lhs {
          true => self.quietly(|this| this.infer_binary(op, member, rhs, span)),
          false => self.quietly(|this| this.infer_binary(op, lhs, member, span)),
        });
        return Ty::union(results.collect::<Vec<Ty>>());
      }
    }
    let (held_lhs, held_rhs) = (self.load(lhs), self.load(rhs));
    // `bool` is an `int`, except that two of them under `&`, `|` and `^` give a `bool`.
    let bits = matches!(op, BinaryOp::BitOr | BinaryOp::BitAnd | BinaryOp::BitXor);
    let as_int = |ty: Ty| match ty {
      Ty::Bool(value) => Ty::Int(value.map(i64::from)),
      ty => ty,
    };
    let (held_lhs, held_rhs) = match (&held_lhs, &held_rhs) {
      (Ty::Bool(_), Ty::Bool(_)) if bits => (held_lhs, held_rhs),
      _ => (as_int(held_lhs), as_int(held_rhs)),
    };
    match (&held_lhs, &held_rhs) {
      // The right one is handed to the left one's method (3.3.8), and what that gives may hold
      // it. So is the left one to the right one's, where its own does not take the other; that
      // of a builtin collection does, and changes neither: what it gives may hold what is in it.
      (Ty::External | Ty::Error, _) | (_, Ty::External | Ty::Error) => {
        if rhs.reaches_state() {
          self.forget_held(rhs);
        }
        match lhs.is_collection() && held_lhs.is_collection() {
          true => self.forget_held(&held_lhs),
          false if lhs.reaches_state() => self.forget_held(lhs),
          _ => {}
        }
        Ty::External
      }
      // `NoneType` defines no operator methods, and those of the builtin values take no `None`
      // (3.3.8): either way round, Python refuses it. `str % None` formats, and a class's
      // `type.__ror__` makes a union of `None | int`: neither is a value here.
      (Ty::None, other) | (other, Ty::None)
        if builtin_value(other) && !(op == BinaryOp::Mod && matches!(held_lhs, Ty::Str(_) | Ty::StrAround(_))) =>
      {
        self.refuse(op, &held_lhs, &held_rhs, span)
      }
      _ if bits => self.infer_bits(op, lhs, rhs, &held_lhs, &held_rhs, span),

      (Ty::Int(_), Ty::Int(Some(0)))
        if matches!(op, BinaryOp::Mod | BinaryOp::FloorDiv) && !self.usage.literal_divisor =>
      {
        let message = match op {
          BinaryOp::Mod => "integer modulo by zero",
          _ => "integer division or modulo by zero",
        };
        self.error(Rule::DivisionByZero, message.to_string(), span);
        Ty::Error
      }
      (Ty::Int(_), Ty::Int(Some(shift)))
        if *shift < 0 && matches!(op, BinaryOp::LShift | BinaryOp::RShift) =>
      {
        self.error(
          Rule::UnsupportedOperand,
          "negative shift count".to_string(),
          span,
        );
        Ty::Error
      }
      (Ty::Int(a), Ty::Int(b)) if op == BinaryOp::Pow => match (a, b) {
        (Some(0), Some(b)) if *b < 0 && !self.usage.literal_divisor => {
          self.error(
            Rule::DivisionByZero,
            "0.0 cannot be raised to a negative power".to_string(),
            span,
          );
          Ty::Error
        }
        // A negative exponent gives a float.
        (_, Some(b)) if *b < 0 => Ty::Float(
          as_float(&held_lhs)
            .flatten()
            .map(|a| a.powi(*b as i32))
            .filter(|power| power.is_finite()),
        ),
        (a, Some(b)) => Ty::Int(
          a.zip(u32::try_from(*b).ok())
            .and_then(|(a, b)| a.checked_pow(b)),
        ),
        // Which, it depends on the exponent's sign.
        (_, None) => Ty::union([Ty::Int(None), Ty::Float(None)]),
      },
      (Ty::Int(_), Ty::Int(_)) if op == BinaryOp::MatMul => self.refuse(op, lhs, rhs, span),
      (Ty::Int(a), Ty::Int(b)) if op != BinaryOp::Div => {
        let folded = a.zip(*b).and_then(|(a, b)| match op {
          BinaryOp::Add => a.checked_add(b),
          BinaryOp::Sub => a.checked_sub(b),
          BinaryOp::Mul => a.checked_mul(b),
          // Python's remainder has the sign of the divisor, and its quotient is rounded down.
          BinaryOp::Mod => a.checked_rem(b).map(|r| {
            if r != 0 && (r < 0) != (b < 0) {
              r + b
            } else {
              r
            }
          }),
          BinaryOp::FloorDiv => a.checked_div(b).map(|q| {
            if a % b != 0 && (a < 0) != (b < 0) {
              q - 1
            } else {
              q
            }
          }),
          BinaryOp::LShift => u32::try_from(b)
            .ok()
            .filter(|b| *b < 64)
            .and_then(|b| i64::try_from(i128::from(a) << b).ok()),
          BinaryOp::RShift => Some(a >> b.min(63)),
          _ => None,
        });
        Ty::Int(folded)
      }

      (Ty::Int(_) | Ty::Float(_), Ty::Int(_) | Ty::Float(_)) => {
        // A float has no bits to shift, combine or multiply as matrices.
        if matches!(op, BinaryOp::LShift | BinaryOp::RShift | BinaryOp::MatMul) {
          return self.refuse(op, lhs, rhs, span);
        }
        let (a, b) = (as_float(&held_lhs).unwrap(), as_float(&held_rhs).unwrap());
        // Not `1 / 0` written out, which nobody writes but to raise.
        if matches!(op, BinaryOp::Div | BinaryOp::Mod | BinaryOp::FloorDiv)
          && b == Some(0.0)
          && !self.usage.literal_divisor
        {
          let message = match op {
            BinaryOp::Mod => "float modulo",
            BinaryOp::FloorDiv => "float floor division by zero",
            _ => "division by zero",
          };
          self.error(Rule::DivisionByZero, message.to_string(), span);
          return Ty::Error;
        }
        if op == BinaryOp::Pow {
          return match (a, b) {
            (Some(a), Some(b)) if a == 0.0 && b < 0.0 && !self.usage.literal_divisor => {
              self.error(
                Rule::DivisionByZero,
                "0.0 cannot be raised to a negative power".to_string(),
                span,
              );
              Ty::Error
            }
            // A negative number to a fractional power is a complex number; one too large
            // raises `OverflowError`. Neither is a float to claim.
            (Some(a), Some(b)) if a < 0.0 && b.fract() != 0.0 => Ty::External,
            (Some(a), Some(b)) if !a.powf(b).is_finite() => Ty::External,
            (Some(a), Some(b)) => Ty::Float(Some(a.powf(b))),
            // A negative number not known to a fractional power not known may be complex.
            (a, b) if a.is_none_or(|a| a < 0.0) && b.is_none_or(|b| b.fract() != 0.0) => {
              Ty::External
            }
            _ => Ty::Float(None),
          };
        }
        Ty::Float(a.zip(b).map(|(a, b)| match op {
          BinaryOp::Add => a + b,
          BinaryOp::Sub => a - b,
          BinaryOp::Mul => a * b,
          BinaryOp::Div => a / b,
          BinaryOp::FloorDiv => (a / b).floor(),
          // With the sign of the divisor, as Python's is.
          BinaryOp::Mod => {
            let r = a % b;
            if r != 0.0 && (r < 0.0) != (b < 0.0) {
              r + b
            } else {
              r
            }
          }
          _ => f64::NAN,
        }).filter(|folded| folded.is_finite()))
      }

      // A string that keeps being added to itself doubles each time; past a length nobody
      // writes out, it is just a string.
      (Ty::Str(_) | Ty::StrAround(_), Ty::Str(_) | Ty::StrAround(_)) if op == BinaryOp::Add => {
        Ty::str_concat(&held_lhs, &held_rhs, MAX_STRING_VALUE).unwrap_or(Ty::Str(None))
      }
      // A string written out, repeated a number of times written out.
      (Ty::Str(Some(value)), Ty::Int(Some(count))) | (Ty::Int(Some(count)), Ty::Str(Some(value)))
        if op == BinaryOp::Mul =>
      {
        match super::strings::repeat(value, *count) {
          super::strings::Folded::Text(text) => Ty::Str(Some(text.into())),
          _ => Ty::Str(None),
        }
      }
      (Ty::Str(_) | Ty::StrAround(_), Ty::Int(_)) | (Ty::Int(_), Ty::Str(_) | Ty::StrAround(_)) if op == BinaryOp::Mul => Ty::Str(None),
      // A string written out, formatted with values that are known: what it gives, or that it
      // raises (see `strings::printf`).
      (Ty::Str(Some(fmt)), _)
        if op == BinaryOp::Mod
          && let Some(folded) = {
            let fmt = fmt.clone();
            self.fold_printf(&fmt, &held_rhs, span)
          } =>
      {
        folded
      }
      // A string formatted with values: a string, unless what it is formatted with is a
      // string of a class that answers `%` itself. Each value is shown as the format says,
      // through its `__str__`, `__repr__` or `__int__`. Formatting with the wrong values
      // raises, which is not checked.
      // Written out, the text before its first conversion and after its last is known.
      (Ty::Str(_) | Ty::StrAround(_), formatted) if op == BinaryOp::Mod && self.formats_as_str(formatted) => {
        self.used_through(rhs, super::FORMATTING);
        match &held_lhs {
          Ty::Str(Some(fmt)) if !self.scope.heap.is_declared(lhs) => match super::strings::printf_ends(fmt) {
            Some((start, end)) => Ty::str_around(start, end),
            None => Ty::Str(None),
          },
          _ => Ty::Str(None),
        }
      }

      // A new collection holding the same elements.
      (Ty::List(a, mine), Ty::List(b, theirs)) if op == BinaryOp::Add => {
        let elements = Ty::union([(**a).clone(), (**b).clone()]);
        let items = mine
          .as_ref()
          .zip(theirs.as_ref())
          .and_then(|(mine, theirs)| {
            let items: Vec<Ty> = mine.iter().chain(theirs.iter()).cloned().collect();
            Ty::trackable(&items).then(|| crate::ty::Shared::new(items))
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
      // Of a length not known, if either is.
      (Ty::TupleOf(a), Ty::TupleOf(b)) if op == BinaryOp::Add => Ty::TupleOf(Box::new(a.join(b))),
      (Ty::TupleOf(a), Ty::Tuple(b)) | (Ty::Tuple(b), Ty::TupleOf(a)) if op == BinaryOp::Add => {
        Ty::TupleOf(Box::new(Ty::union(b.iter().cloned().chain(std::iter::once((**a).clone())))))
      }
      (Ty::Tuple(a), Ty::Tuple(b)) if op == BinaryOp::Add => {
        Ty::Tuple(a.iter().chain(b).cloned().collect())
      }
      // What is left of a set when another's elements are taken out: some of its own.
      (Ty::Set(elements), Ty::Set(_)) if op == BinaryOp::Sub => {
        self.alloc(Ty::Set(elements.clone()))
      }

      (Ty::Str(_) | Ty::StrAround(_), Ty::Str(_) | Ty::StrAround(_) | Ty::Int(_) | Ty::Float(_))
      | (Ty::Int(_) | Ty::Float(_), Ty::Str(_) | Ty::StrAround(_)) => self.refuse(op, lhs, rhs, span),

      // TODO: operator constraints on ducks.
      _ => {
        // The result may hold what the operands hold (`tuple * 2`), without saying so.
        self.forget_held(lhs);
        self.forget_held(rhs);
        Ty::External
      }
    }
  }

  /// Reports that Python refuses `lhs op rhs`, values of builtin types without a method for it.
  fn refuse(&mut self, op: BinaryOp, lhs: &Ty, rhs: &Ty, span: TextRange) -> Ty {
    self.error(
      Rule::UnsupportedOperand,
      format!(
        "unsupported operand types for `{}`: `{lhs}` and `{rhs}`",
        op.symbol()
      ),
      span,
    );
    Ty::Error
  }

  /// `lhs op rhs` for `|`, `&` or `^`, the operands held as `held_lhs` and `held_rhs`, where
  /// neither has a method for it of the project's: the bits of two numbers or bools; the union,
  /// common elements or elements in one only of two sets; the union of two dicts. Anything else
  /// is not known, and nothing is claimed about it.
  fn infer_bits(
    &mut self,
    op: BinaryOp,
    lhs: &Ty,
    rhs: &Ty,
    held_lhs: &Ty,
    held_rhs: &Ty,
    span: TextRange,
  ) -> Ty {
    let fold = |a: i64, b: i64| match op {
      BinaryOp::BitAnd => a & b,
      BinaryOp::BitXor => a ^ b,
      _ => a | b,
    };
    match (held_lhs, held_rhs) {
      (Ty::Bool(a), Ty::Bool(b)) => {
        Ty::Bool(a.zip(*b).map(|(a, b)| fold(i64::from(a), i64::from(b)) != 0))
      }
      (Ty::Int(a), Ty::Int(b)) => Ty::Int(a.zip(*b).map(|(a, b)| fold(a, b))),
      // A float has no bits.
      (Ty::Float(_), Ty::Int(_) | Ty::Float(_)) | (Ty::Int(_), Ty::Float(_)) => {
        self.refuse(op, lhs, rhs, span)
      }
      (Ty::Set(a), Ty::Set(_)) if op == BinaryOp::BitAnd => self.alloc(Ty::Set(a.clone())),
      (Ty::Set(a), Ty::Set(b)) if op == BinaryOp::BitXor => {
        self.alloc(Ty::Set(Box::new(Ty::union([(**a).clone(), (**b).clone()]))))
      }
      (Ty::Set(a), Ty::Set(b)) if op == BinaryOp::BitOr => {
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
          ..
        },
        Ty::Dict {
          key: k,
          value: v,
          entries: e,
          ..
        },
      ) if op == BinaryOp::BitOr => {
        let updated = super::collections::updated_entries(entries.as_deref(), e.as_deref());
        let known = match updated {
          Some(_) => None,
          None => super::collections::updated_known(held_lhs, held_rhs),
        };
        let merged = Ty::Dict {
          key: Box::new(Ty::union([(**key).clone(), (**k).clone()])),
          value: Box::new(Ty::union([(**value).clone(), (**v).clone()])),
          entries: updated,
          known,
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
