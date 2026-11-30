//! High-level IR for the subset of Python the checker understands.
//!
//! Parsing is delegated to Ruff's parser; [`lower`] turns its AST into an arena-backed tree that
//! the type checker walks. Anything not modelled yet lowers to [`Stmt::Unsupported`] /
//! [`Expr::Unsupported`], which the checker treats as "unknown" rather than as an error, so new
//! syntax can be supported one construct at a time.

mod lower;

use diagnostics::TextRange;
use la_arena::{Arena, Idx};

pub use lower::lower;

pub type ExprId = Idx<Expr>;

#[derive(Debug, Default)]
pub struct Module {
  pub exprs: Arena<Expr>,
  /// Source range of each expression, indexed in allocation order alongside `exprs`.
  spans: Vec<TextRange>,
  pub body: Vec<Stmt>,
}

impl Module {
  pub fn span(&self, id: ExprId) -> TextRange {
    self.spans[u32::from(id.into_raw()) as usize]
  }
}

#[derive(Debug)]
pub enum Stmt {
  Assign { target: AssignTarget, value: ExprId },
  FunctionDef(FunctionDef),
  ClassDef(ClassDef),
  Return { value: Option<ExprId> },
  Expr(ExprId),
  Unsupported { span: TextRange },
}

#[derive(Debug)]
pub enum AssignTarget {
  Name(String),
  /// `object.attr = ...`
  Attribute {
    object: ExprId,
    attr: String,
  },
}

#[derive(Debug)]
pub struct FunctionDef {
  pub name: String,
  pub name_span: TextRange,
  /// Positional parameters (positional-only and regular), in order.
  pub params: Vec<Param>,
  /// `*args`, `**kwargs` or keyword-only parameters are present; they are not modelled yet.
  pub has_extra_params: bool,
  pub body: Vec<Stmt>,
}

#[derive(Debug)]
pub struct Param {
  pub name: String,
  pub span: TextRange,
  pub has_default: bool,
}

#[derive(Debug)]
pub struct ClassDef {
  pub name: String,
  pub name_span: TextRange,
  pub body: Vec<Stmt>,
}

#[derive(Debug)]
pub enum Expr {
  Int(i64),
  Float(f64),
  Str(String),
  Bool(bool),
  None,
  Name(String),
  Attribute {
    object: ExprId,
    attr: String,
  },
  /// A call with positional arguments only; other call shapes are `Unsupported` for now.
  Call {
    callee: ExprId,
    args: Vec<ExprId>,
  },
  Binary {
    op: BinaryOp,
    lhs: ExprId,
    rhs: ExprId,
  },
  Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
  Add,
  Sub,
  Mul,
  Div,
}

impl BinaryOp {
  pub fn symbol(self) -> &'static str {
    match self {
      BinaryOp::Add => "+",
      BinaryOp::Sub => "-",
      BinaryOp::Mul => "*",
      BinaryOp::Div => "/",
    }
  }
}
