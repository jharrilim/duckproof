//! Inferred function signatures: what each function requires of its parameters, as a report in
//! its own right (for readers of unannotated code) rather than only as the basis for errors.

use std::fmt;

use diagnostics::TextRange;

use crate::ty::Ty;

#[derive(Debug, Clone, PartialEq)]
pub struct Signature {
  /// Qualified as Python's `__qualname__`: `Class.method`, `outer.<locals>.inner`.
  pub name: String,
  /// Where the function's name is defined.
  pub span: TextRange,
  pub params: Vec<SignatureParam>,
  /// `*args`, `**kwargs` or keyword-only parameters exist; they are not modelled yet.
  pub has_extra_params: bool,
  /// Return type inferred from the definition alone. Usually `Unknown` when the result depends
  /// on the arguments; individual calls are more precise.
  pub ret: Ty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SignatureParam {
  pub name: String,
  /// What the body requires of the argument; `Unknown` when it requires nothing we model.
  pub constraint: Ty,
  pub has_default: bool,
}

/// `def name(param: Constraint, other=..., ...) -> Return`, leaving out what is unknown.
impl fmt::Display for Signature {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "def {}(", self.name)?;
    for (i, param) in self.params.iter().enumerate() {
      if i > 0 {
        write!(f, ", ")?;
      }
      write!(f, "{}", param.name)?;
      let constrained = param.constraint != Ty::Unknown;
      if constrained {
        write!(f, ": {}", param.constraint)?;
      }
      if param.has_default {
        write!(f, "{}", if constrained { " = ..." } else { "=..." })?;
      }
    }
    if self.has_extra_params {
      write!(
        f,
        "{}",
        if self.params.is_empty() {
          "..."
        } else {
          ", ..."
        }
      )?;
    }
    write!(f, ")")?;
    if self.ret != Ty::Unknown {
      write!(f, " -> {}", self.ret)?;
    }
    Ok(())
  }
}
