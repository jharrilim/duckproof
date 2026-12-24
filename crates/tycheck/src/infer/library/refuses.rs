//! What builtin functions refuse of the values they are given (Library Reference, "Built-in Functions"):
//! text that is no number, a character past the last, a step of zero.

use diagnostics::{Diagnostic, Rule};
use hir::ExprId;

use crate::infer::TyCheck;
use crate::infer::call::CallArgs;
use crate::ty::Ty;

/// The number `int(text, base)` reads (2.6.1, and `int`): `Err` where it is no such number, which
/// raises `ValueError`; `Ok(None)` for one not worked out here.
fn int_written(text: &str, base: u32) -> Result<Option<i64>, ()> {
  if !plain(text) {
    return Ok(None);
  }
  let text = text.trim();
  let (negative, digits) = match text.strip_prefix(['-', '+']) {
    Some(rest) => (text.starts_with('-'), rest),
    None => (false, text),
  };
  let lower = digits.to_ascii_lowercase();
  let prefixed = [("0x", 16), ("0o", 8), ("0b", 2)]
    .into_iter()
    .find(|(prefix, of)| lower.starts_with(prefix) && (base == 0 || base == *of));
  let (digits, base) = match (prefixed, base) {
    // One underscore may follow the prefix.
    (Some((_, of)), _) => (lower[2..].strip_prefix('_').unwrap_or(&lower[2..]), of),
    // A number that starts with a zero and is not zero is written with a prefix.
    (None, 0) if lower.starts_with('0') && lower.contains(|c: char| c.is_ascii_digit() && c != '0') => return Err(()),
    (None, 0) => (&lower[..], 10),
    (None, base) => (&lower[..], base),
  };
  if !separated(digits, |c| c.is_digit(base)) {
    return Err(());
  }
  let value = i64::from_str_radix(&digits.replace('_', ""), base).ok();
  Ok(value.map(|value| if negative { -value } else { value }))
}

/// The same of `float(text)`.
fn float_written(text: &str) -> Result<Option<f64>, ()> {
  if !plain(text) {
    return Ok(None);
  }
  let text = text.trim();
  let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text).to_ascii_lowercase();
  if matches!(&*unsigned, "inf" | "infinity" | "nan") {
    return Ok(None);
  }
  let digits = |part: &str| separated(part, |c| c.is_ascii_digit());
  let (number, exponent) = match unsigned.split_once('e') {
    Some((number, exponent)) => (number, Some(exponent)),
    None => (&*unsigned, None),
  };
  let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
  let written = (digits(whole) || whole.is_empty())
    && (digits(fraction) || fraction.is_empty())
    && !(whole.is_empty() && fraction.is_empty())
    && exponent.is_none_or(|exponent| digits(exponent.strip_prefix(['-', '+']).unwrap_or(exponent)));
  match written {
    true => Ok(text.replace('_', "").parse().ok()),
    false => Err(()),
  }
}

/// Whether `text` is of the characters whose reading is worked out here: a digit of another script is one to
/// Python too, and so is some other white space.
fn plain(text: &str) -> bool {
  text.len() < 1000 && text.chars().all(|c| matches!(c, ' '..='~' | '\t' | '\n' | '\r'))
}

/// Whether `text` is digits, with no more than one underscore between any two.
fn separated(text: &str, digit: impl Fn(char) -> bool) -> bool {
  text.split('_').all(|part| !part.is_empty() && part.chars().all(&digit))
}

/// Whether `mode` is none that `open` takes. `U` is one for some versions of Python.
fn no_mode(mode: &str) -> bool {
  let count = |of: &str| mode.chars().filter(|c| of.contains(*c)).count();
  let repeated = mode.chars().enumerate().any(|(at, c)| mode.chars().take(at).any(|other| other == c));
  !mode.contains('U') && (repeated || count("xrwabt+") != mode.chars().count() || count("xrwa") != 1 || count("bt") > 1)
}

/// Why `ValueError` is raised, or `TypeError`, by its message.
enum Refused {
  Value(String),
  Type(String),
  DividesByZero,
}

impl TyCheck<'_> {
  /// `int(value)` and `float(value)` of a value that is no such number: reported, at `at`.
  pub(in crate::infer) fn refuses_to_convert(&mut self, builtin: &str, value: &Ty, base: Option<&Ty>, at: ExprId) -> bool {
    let relied = self.relied.on_declared.get();
    let held = self.load(value).undeclared_member();
    let refused = match (&held, base.map(|base| self.load(base))) {
      (Ty::Str(Some(text)), base) if builtin == "int" && !(self.on_python2() && text.contains('_')) => {
        let base = match base {
          None => Some(10),
          Some(Ty::Int(Some(base))) => u32::try_from(base).ok().filter(|base| *base == 0 || (2..=36).contains(base)),
          Some(_) => {
            self.relied.on_declared.set(relied);
            return false;
          }
        };
        match base {
          None => Some(Refused::Value("`int`'s base must be 0, or 2 to 36".to_string())),
          Some(base) => int_written(text, base)
            .is_err()
            .then(|| Refused::Value(format!("`{text:?}` is not an integer in base {base}"))),
        }
      }
      (Ty::Str(Some(text)), None) if builtin == "float" && !(self.on_python2() && text.contains('_')) => {
        float_written(text)
          .is_err()
          .then(|| Refused::Value(format!("`{text:?}` is not a number")))
      }
      (held, None) if matches!(builtin, "int" | "float") && holds_items(held) => {
        Some(Refused::Type(format!("`{}` cannot be passed to `{builtin}`", self.show(value))))
      }
      _ => None,
    };
    self.report_refused(builtin, refused, relied, at)
  }

  /// The number `int(text)`, `int(text, base)` or `float(text)` gives.
  pub(in crate::infer) fn number_read(&self, builtin: &str, text: &str, base: Option<&Ty>) -> Ty {
    match builtin {
      "float" => Ty::Float(float_written(text).ok().flatten()),
      _ => {
        let base = match base {
          None => Some(10),
          Some(Ty::Int(Some(base))) => u32::try_from(*base).ok().filter(|base| *base == 0 || (2..=36).contains(base)),
          Some(_) => None,
        };
        Ty::Int(base.and_then(|base| int_written(text, base).ok().flatten()))
      }
    }
  }

  /// `range` of bounds that are not integers, or with a step of zero.
  pub(in crate::infer) fn refuses_bounds(&mut self, name: &str, tys: &[Ty], bounds: &[ExprId]) -> bool {
    let relied = self.relied.on_declared.get();
    for (at, ty) in tys.iter().enumerate() {
      let held = self.load(ty).undeclared_member();
      let refused = match held {
        Ty::Int(Some(0)) if at == 2 => Some(Refused::Value(format!("`{name}` cannot go by steps of zero"))),
        // Python 2 takes a `float`, with a warning.
        Ty::Float(_) if self.on_python2() => None,
        Ty::Float(_) | Ty::Str(_) | Ty::StrAround(_) => {
          Some(Refused::Type(format!("`{}` cannot be passed to `{name}`", self.show(ty))))
        }
        held if holds_items(&held) => Some(Refused::Type(format!("`{}` cannot be passed to `{name}`", self.show(ty)))),
        _ => None,
      };
      if self.report_refused(name, refused, relied, bounds[at]) {
        return true;
      }
    }
    false
  }

  /// `dict` of something that gives what is not a pair: which of them, and what it holds.
  pub(in crate::infer) fn refuses_pairs(&mut self, pairs: &Ty, at: ExprId) -> bool {
    let relied = self.relied.on_declared.get();
    let given = self.items_given(pairs).and_then(|_| self.items_unpacked(pairs)).unwrap_or_default();
    let mut refused = None;
    for (index, pair) in given.iter().enumerate() {
      match self.items_given(pair) {
        Some((least, most)) if most < 2 || least > 2 => {
          let message = format!("`dict` is made of pairs: item {index}, `{}`, is not one", self.show(pair));
          refused = Some(Refused::Value(message));
          break;
        }
        None if self.has_no_iterator(pair) => {
          let message = format!("`dict` is made of pairs: item {index}, `{}`, cannot be gone through", self.show(pair));
          refused = Some(Refused::Type(message));
          break;
        }
        _ => {}
      }
    }
    self.report_refused("dict", refused, relied, at)
  }

  /// A call of `function`, as the stubs name it, given what it refuses: reported.
  pub(in crate::infer) fn value_refused(&mut self, function: &str, call: &CallArgs<'_>) -> bool {
    let Some(name) = function.strip_prefix("builtins.") else {
      return false;
    };
    if !matches!(name, "chr" | "ord" | "open" | "abs" | "round" | "sum" | "divmod" | "pow")
      || self.on_python2()
    {
      return false;
    }
    let relied = self.relied.on_declared.get();
    let held: Vec<Ty> = call.arg_tys.iter().map(|ty| self.load(ty).undeclared_member()).collect();
    let no_kind = |this: &Self, at: usize| {
      Some(Refused::Type(format!("`{}` cannot be passed to `{name}`", this.show(&call.arg_tys[at]))))
    };
    let mut at = 0;
    let refused = match (name, held.as_slice()) {
      ("chr", [Ty::Int(Some(code))]) if !(0..=0x10_ffff).contains(code) => {
        Some(Refused::Value(format!("{code} is not the number of a character")))
      }
      ("ord", [Ty::Str(Some(text))]) if text.chars().count() != 1 => {
        Some(Refused::Type(format!("`ord` takes one character, not {}", text.chars().count())))
      }
      ("chr", [Ty::Float(_) | Ty::Str(_) | Ty::StrAround(_)]) | ("ord", [Ty::Int(_) | Ty::Float(_)]) => no_kind(self, 0),
      ("abs" | "round", [Ty::Str(_) | Ty::StrAround(_), ..]) => no_kind(self, 0),
      ("chr" | "ord" | "abs" | "round", [given, ..]) if holds_items(given) => no_kind(self, 0),
      // It starts from 0, to which only a number is added.
      ("sum", [_]) if call.keywords.is_empty() => {
        let items = self.items_given(&call.arg_tys[0]).and_then(|_| self.items_unpacked(&call.arg_tys[0]));
        let first = items.unwrap_or_default().into_iter().next();
        let first = first.filter(|first| {
          let held = self.load(first);
          matches!(held, Ty::Str(_) | Ty::StrAround(_) | Ty::None) || holds_items(&held)
        });
        first.map(|first| Refused::Type(format!("`sum` starts from 0, to which `{}` cannot be added", self.show(&first))))
      }
      ("divmod", [Ty::Int(_) | Ty::Float(_) | Ty::Bool(_), Ty::Int(Some(0))]) => {
        at = 1;
        Some(Refused::DividesByZero)
      }
      ("pow", [Ty::Int(_), Ty::Int(_), Ty::Int(Some(0))]) => {
        at = 2;
        Some(Refused::Value("`pow` cannot take the remainder by 0".to_string()))
      }
      ("open", given) => {
        let named = call.keywords.iter().zip(&call.keyword_tys).find(|((keyword, _), _)| keyword == "mode");
        match (given.get(1), named) {
          (Some(Ty::Str(Some(mode))), _) if no_mode(&mode) => {
            at = 1;
            Some(Refused::Value(format!("`{mode:?}` is no mode to open a file in")))
          }
          (None, Some(((_, value), Ty::Str(Some(mode))))) if no_mode(&mode) => {
            let refused = Refused::Value(format!("`{mode:?}` is no mode to open a file in"));
            return self.report_refused(name, Some(refused), relied, *value);
          }
          _ => None,
        }
      }
      _ => None,
    };
    let at = call.args.get(at).copied().unwrap_or(call.call);
    self.report_refused(name, refused, relied, at)
  }

  /// Reports what the builtin `name` `refused`, at `at`. Where that is nothing, or the project puts something
  /// else under the name, what looking rested on is let go of.
  fn report_refused(&mut self, name: &str, refused: Option<Refused>, relied: bool, at: ExprId) -> bool {
    let span = self.module.span(at);
    // Asked last: it looks through the whole project.
    match refused.filter(|_| !self.library_name_replaced(name)) {
      None => {
        self.relied.on_declared.set(relied);
        return false;
      }
      Some(Refused::Value(message)) => self.error(Rule::BadValue, message, span),
      Some(Refused::DividesByZero) => self.error(Rule::DivisionByZero, "division by zero".to_string(), span),
      Some(Refused::Type(message)) => {
        let finding = Diagnostic::new(Rule::DuckConstraint, format!("{message}: it raises `TypeError`"), span);
        // `TypeError` alone, which a handler for `AttributeError` lets through.
        self.report_raising(finding, Rule::UnsupportedOperand);
      }
    }
    true
  }
}

/// Whether `ty` is a collection of Python's own: no number, nor text.
fn holds_items(ty: &Ty) -> bool {
  matches!(
    ty,
    Ty::List(..) | Ty::Set(..) | Ty::Dict { .. } | Ty::Tuple(_) | Ty::TupleOf(_) | Ty::Range(_)
  )
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn integers() {
    for (text, base, value) in [
      ("12", 10, 12), (" -7\n", 10, -7), ("1_000", 10, 1000), ("ff", 16, 255), ("0xFF", 16, 255), ("0x_f", 0, 15),
      ("00", 0, 0), ("0b11", 2, 3), ("0b1", 16, 177), ("z", 36, 35),
    ] {
      assert_eq!(int_written(text, base), Ok(Some(value)), "{text}");
    }
    for (text, base) in [
      ("", 10), (" ", 10), ("abc", 10), ("1.5", 10), ("1__0", 10), ("_1", 10), ("1_", 10), ("+-1", 10), ("- 1", 10),
      ("0x1f", 10), ("zz", 16), ("012", 0), ("0x", 16), ("2", 2),
    ] {
      assert_eq!(int_written(text, base), Err(()), "{text}");
    }
    assert_eq!(int_written("٣", 10), Ok(None));
  }

  #[test]
  fn floats() {
    for (text, value) in [("1.5", 1.5), (" 1e5 ", 1e5), (".5", 0.5), ("5.", 5.0), ("-1_0.0_1", -10.01), ("1E-2", 0.01)] {
      assert_eq!(float_written(text), Ok(Some(value)), "{text}");
    }
    for text in ["", ".", "x1", "1e", "1.2.3", "1,5", "e5", "1_.5", "0x1", "1 2"] {
      assert_eq!(float_written(text), Err(()), "{text}");
    }
    assert_eq!(float_written("-Infinity"), Ok(None));
  }

  #[test]
  fn modes() {
    assert!(["r", "rb", "w+", "r+b", "xt", "br", "rU"].iter().all(|mode| !no_mode(mode)));
    assert!(["", "q", "rw", "b", "rbt", "rr", "+"].iter().all(|mode| no_mode(mode)));
  }
}
