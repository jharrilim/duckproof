//! Type annotations, read for their shape.
//!
//! An annotation is an expression, but one written to be read as a type: `list[int]` is not
//! a subscript of a list, and `"Node"` is the class `Node`, quoted because it is not defined
//! yet. What it names is resolved by the checker where it is used.

use std::fmt;

use ruff_python_ast as ast;
use ruff_python_parser::parse_expression;

#[derive(Debug, Clone, PartialEq)]
pub enum Annotation {
  /// `int`, `Node`, `typing.Any`: a name, without what it is qualified by.
  Name(String),
  /// `models.User`, `typing.Any`: a name reached through another, written out in full. Which
  /// class of the project it is, if any, is not followed; only what the name means in
  /// `typing`, and in a stub what the module it names has.
  Qualified(String),
  /// `list[int]`, `Optional[Node]`, `Callable[[int], str]`. A name from `typing` is without
  /// what it is qualified by (`typing.List[int]` is `List`); any other is written out in full
  /// (`types.MappingProxyType[str, int]`).
  Generic(String, Vec<Annotation>),
  /// `int | None`.
  Union(Vec<Annotation>),
  /// `None`.
  None,
  /// `Literal[1, "a"]`: each of the values it may be.
  Literal(Vec<LiteralValue>),
  /// The bracketed list of parameter types in `Callable[[int, str], bool]`.
  List(Vec<Annotation>),
  /// `...`, as in `tuple[int, ...]` and `Callable[..., int]`.
  Ellipsis,
  /// Something this does not read: taken to say nothing.
  Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LiteralValue {
  Int(i64),
  Str(String),
  Bool(bool),
  None,
}

/// Where those names are defined.
pub const TYPING_MODULES: &[&str] = &["typing", "typing_extensions", "collections.abc"];

/// The names from `typing` that take arguments and are read here.
const TYPING_GENERICS: &[&str] = &[
  "List",
  "Set",
  "FrozenSet",
  "Dict",
  "Tuple",
  "Optional",
  "Union",
  "Callable",
  "Iterable",
  "Iterator",
  "Sequence",
  "Collection",
  "Generator",
  "Literal",
];

impl Annotation {
  /// Reads the annotation `expr`.
  pub(crate) fn of(expr: &ast::Expr) -> Annotation {
    match expr {
      ast::Expr::Name(name) => Annotation::Name(name.id.as_str().to_string()),
      ast::Expr::Attribute(attribute) => {
        Annotation::Qualified(dotted(expr).unwrap_or_else(|| attribute.attr.as_str().to_string()))
      }
      ast::Expr::NoneLiteral(_) => Annotation::None,
      ast::Expr::EllipsisLiteral(_) => Annotation::Ellipsis,
      // A quoted annotation is the annotation it quotes.
      ast::Expr::StringLiteral(string) => match parse_expression(string.value.to_str()) {
        Ok(parsed) => Annotation::of(&parsed.syntax().body),
        Err(_) => Annotation::Unknown,
      },
      ast::Expr::BinOp(binary) if binary.op == ast::Operator::BitOr => {
        let mut members = Vec::new();
        for side in [&binary.left, &binary.right] {
          match Annotation::of(side) {
            Annotation::Union(inner) => members.extend(inner),
            member => members.push(member),
          }
        }
        Annotation::Union(members)
      }
      ast::Expr::Subscript(subscript) => {
        let name = match Annotation::of(&subscript.value) {
          Annotation::Name(name) => name,
          // `typing.List[int]` is read as `List[int]`; anything else by that route keeps its
          // full name: `nodes.List` is another class, and `t.List` is one of `typing` only where
          // `t` is.
          Annotation::Qualified(name) => match name.rsplit_once('.') {
            Some((of, short)) if TYPING_MODULES.contains(&of) && TYPING_GENERICS.contains(&short) => {
              short.to_string()
            }
            _ => name,
          },
          _ => return Annotation::Unknown,
        };
        let arguments: Vec<&ast::Expr> = match &*subscript.slice {
          ast::Expr::Tuple(tuple) => tuple.elts.iter().collect(),
          single => vec![single],
        };
        if last(&name) == "Literal" {
          let values: Option<Vec<LiteralValue>> =
            arguments.iter().map(|value| literal(value)).collect();
          return values.map_or(Annotation::Unknown, Annotation::Literal);
        }
        Annotation::Generic(name, arguments.into_iter().map(Annotation::of).collect())
      }
      ast::Expr::List(list) => Annotation::List(list.elts.iter().map(Annotation::of).collect()),
      _ => Annotation::Unknown,
    }
  }
}

/// `a.b.c`, written out, for an attribute read through names alone.
fn dotted(expr: &ast::Expr) -> Option<String> {
  match expr {
    ast::Expr::Name(name) => Some(name.id.as_str().to_string()),
    ast::Expr::Attribute(attribute) => {
      Some(format!("{}.{}", dotted(&attribute.value)?, attribute.attr))
    }
    _ => None,
  }
}

/// The last component of a dotted name: `c` of `a.b.c`.
pub fn last(name: &str) -> &str {
  name.rsplit('.').next().unwrap_or(name)
}

fn literal(expr: &ast::Expr) -> Option<LiteralValue> {
  match expr {
    ast::Expr::NumberLiteral(number) => match &number.value {
      ast::Number::Int(int) => int.as_i64().map(LiteralValue::Int),
      _ => None,
    },
    ast::Expr::UnaryOp(unary) if unary.op == ast::UnaryOp::USub => match literal(&unary.operand)? {
      LiteralValue::Int(value) => value.checked_neg().map(LiteralValue::Int),
      _ => None,
    },
    ast::Expr::StringLiteral(string) => Some(LiteralValue::Str(string.value.to_str().to_string())),
    ast::Expr::BooleanLiteral(boolean) => Some(LiteralValue::Bool(boolean.value)),
    ast::Expr::NoneLiteral(_) => Some(LiteralValue::None),
    _ => None,
  }
}

/// As it would be written, without quotes or qualifying names.
impl fmt::Display for Annotation {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    fn list(f: &mut fmt::Formatter<'_>, items: &[Annotation], separator: &str) -> fmt::Result {
      for (i, item) in items.iter().enumerate() {
        if i > 0 {
          write!(f, "{separator}")?;
        }
        write!(f, "{item}")?;
      }
      Ok(())
    }
    match self {
      Annotation::Name(name) | Annotation::Qualified(name) => write!(f, "{}", last(name)),
      Annotation::Generic(name, arguments) => {
        write!(f, "{}[", last(name))?;
        list(f, arguments, ", ")?;
        write!(f, "]")
      }
      Annotation::Union(members) => list(f, members, " | "),
      Annotation::None => write!(f, "None"),
      Annotation::Literal(values) => {
        write!(f, "Literal[")?;
        for (i, value) in values.iter().enumerate() {
          if i > 0 {
            write!(f, ", ")?;
          }
          match value {
            LiteralValue::Int(value) => write!(f, "{value}")?,
            LiteralValue::Str(value) => write!(f, "{value:?}")?,
            LiteralValue::Bool(true) => write!(f, "True")?,
            LiteralValue::Bool(false) => write!(f, "False")?,
            LiteralValue::None => write!(f, "None")?,
          }
        }
        write!(f, "]")
      }
      Annotation::List(items) => {
        write!(f, "[")?;
        list(f, items, ", ")?;
        write!(f, "]")
      }
      Annotation::Ellipsis => write!(f, "..."),
      Annotation::Unknown => write!(f, "Unknown"),
    }
  }
}
