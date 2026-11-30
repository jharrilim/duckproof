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
  /// The name of the `*args` parameter, if there is one.
  pub vararg: Option<String>,
  /// The name of the `**kwargs` parameter, if there is one.
  pub kwarg: Option<String>,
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
  pub keyword_only: bool,
}

/// `def name(param: Constraint, other=..., *args, key, **kwargs) -> Return`, leaving out what
/// is unknown.
impl fmt::Display for Signature {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let mut parts: Vec<String> = Vec::new();
    let mut star_written = false;
    for param in &self.params {
      if param.keyword_only && !star_written {
        parts.push(match &self.vararg {
          Some(name) => format!("*{name}"),
          None => "*".to_string(),
        });
        star_written = true;
      }
      let mut part = param.name.clone();
      let constrained = param.constraint != Ty::Unknown;
      if constrained {
        part.push_str(&format!(": {}", param.constraint));
      }
      if param.has_default {
        part.push_str(if constrained { " = ..." } else { "=..." });
      }
      parts.push(part);
    }
    if let Some(name) = self.vararg.as_ref().filter(|_| !star_written) {
      parts.push(format!("*{name}"));
    }
    if let Some(name) = &self.kwarg {
      parts.push(format!("**{name}"));
    }
    write!(f, "def {}({})", self.name, parts.join(", "))?;
    if self.ret != Ty::Unknown {
      write!(f, " -> {}", self.ret)?;
    }
    Ok(())
  }
}
