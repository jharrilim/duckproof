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
  /// A method looked up through an instance: calling it passes `receiver` as the first argument.
  BoundMethod {
    receiver: Box<Ty>,
    /// Always a [`Ty::Function`].
    function: Box<Ty>,
  },
  /// A list whose elements are (the join of) this type. Lengths are not tracked: lists change.
  List(Box<Ty>),
  /// A tuple with exactly these elements.
  Tuple(Vec<Ty>),
  Set(Box<Ty>),
  Dict {
    key: Box<Ty>,
    value: Box<Ty>,
  },
  /// The element type of a collection nothing has been put in yet. Joining it with any type
  /// gives that type. It never leaves the collection: reading an element gives `Unknown`.
  Never,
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
      Ty::List(elem) => Ty::List(Box::new(elem.deconst())),
      Ty::Set(elem) => Ty::Set(Box::new(elem.deconst())),
      Ty::Tuple(items) => Ty::Tuple(items.iter().map(Ty::deconst).collect()),
      Ty::Dict { key, value } => Ty::Dict {
        key: Box::new(key.deconst()),
        value: Box::new(value.deconst()),
      },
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
      Ty::Function { .. } | Ty::Class { .. } | Ty::BoundMethod { .. } => Some(true),
      Ty::Tuple(items) => Some(!items.is_empty()),
      // An instance may define `__bool__` or `__len__`; other collections change size.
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
      | Ty::Instance { .. }
      | Ty::BoundMethod { .. }
      | Ty::List(_)
      | Ty::Tuple(_)
      | Ty::Set(_)
      | Ty::Dict { .. } => Some(false),
      Ty::Duck(_) | Ty::Union(_) | Ty::Never | Ty::Unknown | Ty::Error => None,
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
    let mut saw_never = false;
    let mut pending: Vec<Ty> = members.into_iter().collect();
    pending.reverse();
    while let Some(member) = pending.pop() {
      match member {
        Ty::Union(inner) => pending.extend(inner.into_iter().rev()),
        Ty::Unknown | Ty::Error => return Ty::Unknown,
        Ty::Never => saw_never = true,
        member => match merged.iter_mut().find(|m| m.same_kind(&member)) {
          Some(existing) => *existing = existing.merge_same_kind(&member),
          None => merged.push(member),
        },
      }
    }
    match merged.len() {
      0 if saw_never => Ty::Never,
      0 => Ty::Unknown,
      1 => merged.pop().unwrap(),
      _ => Ty::Union(merged),
    }
  }

  /// Whether two union members collapse into one.
  fn same_kind(&self, other: &Ty) -> bool {
    match (self, other) {
      (Ty::Instance { class: a, .. }, Ty::Instance { class: b, .. }) => a == b,
      (Ty::Function { .. }, _) | (Ty::Class { .. }, _) | (Ty::BoundMethod { .. }, _) => {
        self == other
      }
      (Ty::Tuple(a), Ty::Tuple(b)) => a.len() == b.len(),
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
      (Ty::List(a), Ty::List(b)) => Ty::List(Box::new(a.join(b))),
      (Ty::Set(a), Ty::Set(b)) => Ty::Set(Box::new(a.join(b))),
      (Ty::Tuple(a), Ty::Tuple(b)) => Ty::Tuple(a.iter().zip(b).map(|(a, b)| a.join(b)).collect()),
      (Ty::Dict { key, value }, Ty::Dict { key: k, value: v }) => Ty::Dict {
        key: Box::new(key.join(k)),
        value: Box::new(value.join(v)),
      },
      _ => self.deconst(),
    }
  }

  /// The type read out of a collection whose element type is `self`.
  pub fn read_element(&self) -> Ty {
    match self {
      // We may simply not have seen what was put in (through an alias, say).
      Ty::Never => Ty::Unknown,
      elem => elem.clone(),
    }
  }

  /// The type of each item when iterating over a value of this type.
  pub fn iter_element(&self) -> Ty {
    match self {
      Ty::List(elem) | Ty::Set(elem) => elem.read_element(),
      Ty::Dict { key, .. } => key.read_element(),
      Ty::Tuple(items) => Ty::union(items.iter().cloned()),
      Ty::Str(_) => Ty::Str(None),
      Ty::Union(members) => Ty::union(members.iter().map(Ty::iter_element)),
      _ => Ty::Unknown,
    }
  }

  /// The types of `count` names unpacked from a value of this type.
  pub fn unpack(&self, count: usize) -> Vec<Ty> {
    match self {
      Ty::Tuple(items) if items.len() == count => items.clone(),
      Ty::List(_) | Ty::Set(_) => vec![self.iter_element(); count],
      _ => vec![Ty::Unknown; count],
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
      Ty::BoundMethod { function, .. } => match &**function {
        // The receiver fills the first parameter.
        Ty::Function { id, params, ret } => {
          let bound = Ty::Function {
            id: *id,
            params: params.iter().skip(1).cloned().collect(),
            ret: ret.clone(),
          };
          write!(f, "{bound}")
        }
        other => write!(f, "{other}"),
      },
      Ty::List(elem) => write!(f, "list[{elem}]"),
      Ty::Set(elem) => write!(f, "set[{elem}]"),
      Ty::Dict { key, value } => write!(f, "dict[{key}, {value}]"),
      Ty::Tuple(items) => {
        write!(f, "tuple[")?;
        for (i, item) in items.iter().enumerate() {
          if i > 0 {
            write!(f, ", ")?;
          }
          write!(f, "{item}")?;
        }
        if items.is_empty() {
          write!(f, "()")?;
        }
        write!(f, "]")
      }
      Ty::Never => write!(f, "Never"),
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
