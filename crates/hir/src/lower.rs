//! Lowers Ruff's Python AST into [`Module`].

use diagnostics::{Diagnostic, DiagnosticBundle, Ranged, TextRange};
use ruff_python_ast::{self as ast, PySourceType};
use ruff_python_parser::parse_unchecked_source;

use crate::{
  AssignTarget, BinaryOp, BoolOp, ClassDef, CompareOp, Expr, ExprId, FunctionDef, Module, Param,
  Stmt, UnaryOp,
};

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
        has_bases: def.arguments.is_some(),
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
      ast::Stmt::If(stmt) => {
        let test = self.expr(&stmt.test);
        let body = self.block(&stmt.body);
        // Build the `elif` chain from the innermost clause outwards.
        let mut orelse = Vec::new();
        let mut clauses: Vec<(Option<ExprId>, Vec<Stmt>)> = stmt
          .elif_else_clauses
          .iter()
          .map(|clause| {
            let test = clause.test.as_ref().map(|test| self.expr(test));
            (test, self.block(&clause.body))
          })
          .collect();
        while let Some((clause_test, clause_body)) = clauses.pop() {
          orelse = match clause_test {
            Some(test) => vec![Stmt::If {
              test,
              body: clause_body,
              orelse,
            }],
            None => clause_body,
          };
        }
        Stmt::If { test, body, orelse }
      }
      ast::Stmt::While(stmt) if stmt.orelse.is_empty() => Stmt::While {
        test: self.expr(&stmt.test),
        body: self.block(&stmt.body),
      },
      ast::Stmt::For(stmt) if stmt.orelse.is_empty() && !stmt.is_async => {
        let ast::Expr::Name(target) = &*stmt.target else {
          return Stmt::Unsupported { span: stmt.range() };
        };
        Stmt::For {
          target: target.id.as_str().to_string(),
          iter: self.expr(&stmt.iter),
          body: self.block(&stmt.body),
        }
      }
      ast::Stmt::Raise(stmt) => Stmt::Raise {
        value: stmt.exc.as_deref().map(|value| self.expr(value)),
      },
      ast::Stmt::Break(_) => Stmt::Break,
      ast::Stmt::Continue(_) => Stmt::Continue,
      ast::Stmt::Pass(_) => Stmt::Pass,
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
      ast::Expr::UnaryOp(unary) => {
        let op = match unary.op {
          ast::UnaryOp::Not => Some(UnaryOp::Not),
          ast::UnaryOp::USub => Some(UnaryOp::Neg),
          _ => None,
        };
        match op {
          Some(op) => Expr::Unary {
            op,
            operand: self.expr(&unary.operand),
          },
          None => Expr::Unsupported,
        }
      }
      ast::Expr::Compare(compare) => {
        let op = match &*compare.ops {
          [ast::CmpOp::Eq] => Some(CompareOp::Eq),
          [ast::CmpOp::NotEq] => Some(CompareOp::NotEq),
          [ast::CmpOp::Lt] => Some(CompareOp::Lt),
          [ast::CmpOp::LtE] => Some(CompareOp::LtE),
          [ast::CmpOp::Gt] => Some(CompareOp::Gt),
          [ast::CmpOp::GtE] => Some(CompareOp::GtE),
          [ast::CmpOp::Is] => Some(CompareOp::Is),
          [ast::CmpOp::IsNot] => Some(CompareOp::IsNot),
          _ => None,
        };
        match (op, &*compare.operands) {
          (Some(op), [lhs, rhs]) => Expr::Compare {
            op,
            lhs: self.expr(lhs),
            rhs: self.expr(rhs),
          },
          _ => Expr::Unsupported,
        }
      }
      ast::Expr::BoolOp(bool_op) => {
        let op = match bool_op.op {
          ast::BoolOp::And => BoolOp::And,
          ast::BoolOp::Or => BoolOp::Or,
        };
        // `a and b and c` becomes `a and (b and c)`, which evaluates identically.
        let mut operands: Vec<ExprId> = bool_op.values.iter().map(|v| self.expr(v)).collect();
        let mut rhs = operands.pop().expect("a boolean operation has operands");
        while let Some(lhs) = operands.pop() {
          let span = TextRange::new(self.span(lhs).start(), self.span(rhs).end());
          rhs = self.alloc(Expr::BoolOp { op, lhs, rhs }, span);
        }
        return rhs;
      }
      ast::Expr::If(if_exp) => Expr::IfExp {
        test: self.expr(&if_exp.test),
        body: self.expr(&if_exp.body),
        orelse: self.expr(&if_exp.orelse),
      },
      _ => Expr::Unsupported,
    };
    self.alloc(lowered, expr.range())
  }
}
