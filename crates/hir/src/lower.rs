//! Lowers Ruff's Python AST into [`Module`].

use diagnostics::{Diagnostic, DiagnosticBundle, Ranged, TextRange};
use ruff_python_ast::{self as ast, PySourceType};
use ruff_python_parser::parse_unchecked_source;

use crate::{AssignTarget, BinaryOp, ClassDef, Expr, ExprId, FunctionDef, Module, Param, Stmt};

/// Parses and lowers `source`. Syntax errors are reported in the bundle; the parser recovers, so
/// a module is always returned.
pub fn lower(source: &str) -> (Module, DiagnosticBundle) {
  let parsed = parse_unchecked_source(source, PySourceType::Python);

  let mut diagnostics = DiagnosticBundle::default();
  for error in parsed.errors() {
    diagnostics.push(Diagnostic::error(
      "syntax::error",
      error.error.to_string(),
      error.location,
    ));
  }

  let mut module = Module::default();
  module.body = module.block(&parsed.syntax().body);
  (module, diagnostics)
}

impl Module {
  fn alloc(&mut self, expr: Expr, span: TextRange) -> ExprId {
    self.spans.push(span);
    self.exprs.alloc(expr)
  }

  fn block(&mut self, stmts: &[ast::Stmt]) -> Vec<Stmt> {
    stmts.iter().map(|stmt| self.stmt(stmt)).collect()
  }

  fn stmt(&mut self, stmt: &ast::Stmt) -> Stmt {
    match stmt {
      ast::Stmt::FunctionDef(def) => {
        let parameters = &def.parameters;
        let params = parameters
          .posonlyargs
          .iter()
          .chain(parameters.args.iter())
          .map(|param| Param {
            name: param.name().as_str().to_string(),
            span: param.range(),
            has_default: param.default.is_some(),
          })
          .collect();
        Stmt::FunctionDef(FunctionDef {
          name: def.name.as_str().to_string(),
          name_span: def.name.range(),
          params,
          has_extra_params: parameters.vararg.is_some()
            || parameters.kwarg.is_some()
            || !parameters.kwonlyargs.is_empty(),
          body: self.block(&def.body),
        })
      }
      ast::Stmt::ClassDef(def) => Stmt::ClassDef(ClassDef {
        name: def.name.as_str().to_string(),
        name_span: def.name.range(),
        body: self.block(&def.body),
      }),
      ast::Stmt::Assign(assign) if assign.targets.len() == 1 => {
        let target = match &assign.targets[0] {
          ast::Expr::Name(name) => AssignTarget::Name(name.id.as_str().to_string()),
          ast::Expr::Attribute(attribute) => AssignTarget::Attribute {
            object: self.expr(&attribute.value),
            attr: attribute.attr.as_str().to_string(),
          },
          _ => return Stmt::Unsupported { span: stmt.range() },
        };
        Stmt::Assign {
          target,
          value: self.expr(&assign.value),
        }
      }
      ast::Stmt::Return(ret) => Stmt::Return {
        value: ret.value.as_deref().map(|value| self.expr(value)),
      },
      ast::Stmt::Expr(expr) => Stmt::Expr(self.expr(&expr.value)),
      _ => Stmt::Unsupported { span: stmt.range() },
    }
  }

  fn expr(&mut self, expr: &ast::Expr) -> ExprId {
    let lowered = match expr {
      ast::Expr::NumberLiteral(number) => match &number.value {
        ast::Number::Int(int) => int.as_i64().map_or(Expr::Unsupported, Expr::Int),
        ast::Number::Float(float) => Expr::Float(*float),
        ast::Number::Complex { .. } => Expr::Unsupported,
      },
      ast::Expr::StringLiteral(string) => Expr::Str(string.value.to_str().to_string()),
      ast::Expr::BooleanLiteral(boolean) => Expr::Bool(boolean.value),
      ast::Expr::NoneLiteral(_) => Expr::None,
      ast::Expr::Name(name) => Expr::Name(name.id.as_str().to_string()),
      ast::Expr::Attribute(attribute) => Expr::Attribute {
        object: self.expr(&attribute.value),
        attr: attribute.attr.as_str().to_string(),
      },
      ast::Expr::Call(call)
        if call.arguments.keywords.is_empty()
          && !call.arguments.args.iter().any(ast::Expr::is_starred_expr) =>
      {
        Expr::Call {
          callee: self.expr(&call.func),
          args: call
            .arguments
            .args
            .iter()
            .map(|arg| self.expr(arg))
            .collect(),
        }
      }
      ast::Expr::BinOp(binary) => {
        let op = match binary.op {
          ast::Operator::Add => Some(BinaryOp::Add),
          ast::Operator::Sub => Some(BinaryOp::Sub),
          ast::Operator::Mult => Some(BinaryOp::Mul),
          ast::Operator::Div => Some(BinaryOp::Div),
          _ => None,
        };
        match op {
          Some(op) => Expr::Binary {
            op,
            lhs: self.expr(&binary.left),
            rhs: self.expr(&binary.right),
          },
          None => Expr::Unsupported,
        }
      }
      _ => Expr::Unsupported,
    };
    self.alloc(lowered, expr.range())
  }
}
