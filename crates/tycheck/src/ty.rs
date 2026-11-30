//! The type representation.
//!
//! Two ideas carried over from duckstruct:
//!
//! - **Values are types.** A primitive type optionally carries the value known at check time:
//!   `Int(Some(1))` is the type of the literal `1`, `Int(None)` is any `int`.
//! - **Duck constraints.** An unannotated parameter starts as [`Ty::Unknown`] and becomes a
//!   [`Ty::Duck`] listing the attributes the function body uses on it.

use std::fmt;

use indexmap::IndexMap;

pub type FuncId = usize;
pub type ClassId = usize;

#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
  Int(Option<i64>),
  Float(Option<f64>),
  Str(Option<String>),
  Bool(Option<bool>),
  None,
  Function {
    id: FuncId,
    /// Parameter names with their inferred constraints.
    params: Vec<(String, Ty)>,
    /// Return type inferred from the definition alone; calls re-evaluate the body for precision.
    ret: Box<Ty>,
  },
  Class {
    id: ClassId,
    name: String,
  },
  Instance {
    class: ClassId,
    name: String,
    /// Attributes set on the instance itself (e.g. by `__init__`).
    attrs: IndexMap<String, Ty>,
  },
  /// Structural requirement: any object providing these attributes.
  Duck(IndexMap<String, Ty>),
  /// Not known (yet); compatible with everything.
  Unknown,
  /// Result of an expression that already produced a diagnostic; compatible with everything so
  /// one mistake is reported once.
  Error,
}

impl Ty {
  /// Whether the value is fully known at check time.
  pub fn has_value(&self) -> bool {
    matches!(
      self,
      Ty::Int(Some(_)) | Ty::Float(Some(_)) | Ty::Str(Some(_)) | Ty::Bool(Some(_)) | Ty::None
    )
  }

  /// Forgets known values, keeping the shape: `Literal[1]` becomes `int`.
  pub fn deconst(&self) -> Ty {
    match self {
      Ty::Int(_) => Ty::Int(None),
      Ty::Float(_) => Ty::Float(None),
      Ty::Str(_) => Ty::Str(None),
      Ty::Bool(_) => Ty::Bool(None),
      Ty::Instance { class, name, attrs } => Ty::Instance {
        class: *class,
        name: name.clone(),
        attrs: attrs
          .iter()
          .map(|(k, v)| (k.clone(), v.deconst()))
          .collect(),
      },
      other => other.clone(),
    }
  }
}

impl fmt::Display for Ty {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Ty::Int(Some(value)) => write!(f, "Literal[{value}]"),
      Ty::Int(None) => write!(f, "int"),
      Ty::Float(Some(value)) => write!(f, "Literal[{value:?}]"),
      Ty::Float(None) => write!(f, "float"),
      Ty::Str(Some(value)) => write!(f, "Literal[{value:?}]"),
      Ty::Str(None) => write!(f, "str"),
      Ty::Bool(Some(true)) => write!(f, "Literal[True]"),
      Ty::Bool(Some(false)) => write!(f, "Literal[False]"),
      Ty::Bool(None) => write!(f, "bool"),
      Ty::None => write!(f, "None"),
      Ty::Function { params, ret, .. } => {
        write!(f, "(")?;
        for (i, (name, ty)) in params.iter().enumerate() {
          if i > 0 {
            write!(f, ", ")?;
          }
          write!(f, "{name}: {ty}")?;
        }
        write!(f, ") -> {ret}")
      }
      Ty::Class { name, .. } => write!(f, "type[{name}]"),
      Ty::Instance { name, .. } => write!(f, "{name}"),
      Ty::Duck(attrs) => {
        write!(f, "Protocol[")?;
        for (i, (name, ty)) in attrs.iter().enumerate() {
          if i > 0 {
            write!(f, ", ")?;
          }
          match ty {
            Ty::Unknown => write!(f, "{name}")?,
            ty => write!(f, "{name}: {ty}")?,
          }
        }
        write!(f, "]")
      }
      Ty::Unknown => write!(f, "Unknown"),
      Ty::Error => write!(f, "Error"),
    }
  }
}
