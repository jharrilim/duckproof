//! The type representation.
//!
//! Two ideas carried over from duckstruct:
//!
//! - **Values are types.** A primitive type optionally carries the value known at check time:
//!   `Int(Some(1))` is the type of the literal `1`, `Int(None)` is any `int`.
//! - **Duck constraints.** An unannotated parameter starts as [`Ty::Unknown`] and becomes a
//!   [`Ty::Duck`] listing the attributes the function body uses on it.
//!
//! Types from different control-flow paths are combined with [`Ty::join`].

use std::fmt;
use std::mem::discriminant;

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
  Duck(IndexMap<String, DuckAttr>),
  /// One of several types, depending on the path taken. Never empty, nested, or a single member;
  /// build with [`Ty::union`].
  Union(Vec<Ty>),
  /// Not known (yet); compatible with everything.
  Unknown,
  /// Result of an expression that already produced a diagnostic; compatible with everything so
  /// one mistake is reported once.
  Error,
}

/// One attribute of a duck constraint.
#[derive(Debug, Clone, PartialEq)]
pub struct DuckAttr {
  pub ty: Ty,
  /// Read on every path through the function. An attribute read only on some paths is
  /// optional: a caller's object may lack it.
  pub required: bool,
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
      Ty::Union(members) => Ty::union(members.iter().map(Ty::deconst)),
      other => other.clone(),
    }
  }

  /// What `bool(value)` is, when every value of this type agrees.
  pub fn truthiness(&self) -> Option<bool> {
    match self {
      Ty::Int(Some(value)) => Some(*value != 0),
      Ty::Float(Some(value)) => Some(*value != 0.0),
      Ty::Str(Some(value)) => Some(!value.is_empty()),
      Ty::Bool(value) => *value,
      Ty::None => Some(false),
      Ty::Function { .. } | Ty::Class { .. } => Some(true),
      // An instance may define `__bool__` or `__len__`.
      _ => None,
    }
  }

  /// Whether the value is `None`, when that is certain either way.
  pub fn is_none(&self) -> Option<bool> {
    match self {
      Ty::None => Some(true),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_)
      | Ty::Bool(_)
      | Ty::Function { .. }
      | Ty::Class { .. }
      | Ty::Instance { .. } => Some(false),
      Ty::Duck(_) | Ty::Union(_) | Ty::Unknown | Ty::Error => None,
    }
  }

  /// The type of a value that is `self` on one path and `other` on another.
  pub fn join(&self, other: &Ty) -> Ty {
    if self == other {
      return self.clone();
    }
    match (self, other) {
      (Ty::Unknown | Ty::Error, _) | (_, Ty::Unknown | Ty::Error) => Ty::Unknown,
      _ => Ty::union([self.clone(), other.clone()]),
    }
  }

  /// Joins the constraints two paths place on the same parameter. Differs from [`Ty::join`] in
  /// that a path which did not use the parameter makes the other path's attributes optional,
  /// rather than discarding them.
  pub fn join_constraint(&self, other: &Ty) -> Ty {
    match (self, other) {
      (Ty::Unknown, Ty::Duck(attrs)) | (Ty::Duck(attrs), Ty::Unknown) => Ty::Duck(
        attrs
          .iter()
          .map(|(name, attr)| {
            let attr = DuckAttr {
              ty: attr.ty.clone(),
              required: false,
            };
            (name.clone(), attr)
          })
          .collect(),
      ),
      _ => self.join(other),
    }
  }

  /// Builds a union, flattening nested unions and merging members of the same kind:
  /// `Literal[1] | Literal[2]` widens to `int`.
  pub fn union(members: impl IntoIterator<Item = Ty>) -> Ty {
    let mut merged: Vec<Ty> = Vec::new();
    let mut pending: Vec<Ty> = members.into_iter().collect();
    pending.reverse();
    while let Some(member) = pending.pop() {
      match member {
        Ty::Union(inner) => pending.extend(inner.into_iter().rev()),
        Ty::Unknown | Ty::Error => return Ty::Unknown,
        member => match merged.iter_mut().find(|m| m.same_kind(&member)) {
          Some(existing) => *existing = existing.merge_same_kind(&member),
          None => merged.push(member),
        },
      }
    }
    match merged.len() {
      0 => Ty::Unknown,
      1 => merged.pop().unwrap(),
      _ => Ty::Union(merged),
    }
  }

  /// Whether two union members collapse into one.
  fn same_kind(&self, other: &Ty) -> bool {
    match (self, other) {
      (Ty::Instance { class: a, .. }, Ty::Instance { class: b, .. }) => a == b,
      (Ty::Function { .. }, _) | (Ty::Class { .. }, _) => self == other,
      _ => discriminant(self) == discriminant(other),
    }
  }

  fn merge_same_kind(&self, other: &Ty) -> Ty {
    if self == other {
      return self.clone();
    }
    match (self, other) {
      (Ty::Instance { class, name, attrs }, Ty::Instance { attrs: other, .. }) => {
        // An attribute set on only one path may be absent; `Unknown` keeps us from claiming
        // either that it exists with a type or that it is missing.
        let mut merged = IndexMap::new();
        for (key, ty) in attrs {
          let ty = other.get(key).map_or(Ty::Unknown, |o| ty.join(o));
          merged.insert(key.clone(), ty);
        }
        for key in other.keys() {
          merged.entry(key.clone()).or_insert(Ty::Unknown);
        }
        Ty::Instance {
          class: *class,
          name: name.clone(),
          attrs: merged,
        }
      }
      (Ty::Duck(a), Ty::Duck(b)) => {
        let mut merged = IndexMap::new();
        for (key, attr) in a {
          let attr = match b.get(key) {
            Some(other) => DuckAttr {
              ty: attr.ty.join(&other.ty),
              required: attr.required && other.required,
            },
            None => DuckAttr {
              ty: attr.ty.clone(),
              required: false,
            },
          };
          merged.insert(key.clone(), attr);
        }
        for (key, attr) in b {
          merged.entry(key.clone()).or_insert_with(|| DuckAttr {
            ty: attr.ty.clone(),
            required: false,
          });
        }
        Ty::Duck(merged)
      }
      _ => self.deconst(),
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
        for (i, (name, attr)) in attrs.iter().enumerate() {
          if i > 0 {
            write!(f, ", ")?;
          }
          write!(f, "{name}")?;
          if !attr.required {
            write!(f, "?")?;
          }
          if attr.ty != Ty::Unknown {
            write!(f, ": {}", attr.ty)?;
          }
        }
        write!(f, "]")
      }
      Ty::Union(members) => {
        for (i, member) in members.iter().enumerate() {
          if i > 0 {
            write!(f, " | ")?;
          }
          write!(f, "{member}")?;
        }
        Ok(())
      }
      Ty::Unknown => write!(f, "Unknown"),
      Ty::Error => write!(f, "Error"),
    }
  }
}
