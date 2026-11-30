//! Type inference. Like duckstruct's, it doubles as a partial evaluator: literals keep their
//! values, operators fold, and a call re-evaluates the callee's body with the argument types so
//! the result is as precise as the inputs.

mod call;
mod ops;

use diagnostics::{Diagnostic, DiagnosticBundle, TextRange};
use hir::{AssignTarget, Expr, ExprId, FunctionDef, Module, Stmt};
use indexmap::IndexMap;
use la_arena::ArenaMap;

use crate::scope::{Frame, Scope};
use crate::ty::Ty;

pub(crate) struct ClassInfo {
  /// Class-level attributes and methods.
  pub attrs: IndexMap<String, Ty>,
}

pub struct TyCheck<'m> {
  module: &'m Module,
  pub diagnostics: DiagnosticBundle,
  /// Type of every expression as seen from its definition site (for hover / inlay hints).
  pub expr_tys: ArenaMap<ExprId, Ty>,
  functions: Vec<&'m FunctionDef>,
  classes: Vec<ClassInfo>,
  scope: Scope,
  /// Greater than zero while a function body is being re-evaluated for a call.
  call_depth: u32,
}

impl<'m> TyCheck<'m> {
  pub fn new(module: &'m Module) -> Self {
    Self {
      module,
      diagnostics: DiagnosticBundle::default(),
      expr_tys: ArenaMap::default(),
      functions: Vec::new(),
      classes: Vec::new(),
      scope: Scope::default(),
      call_depth: 0,
    }
  }

  pub fn infer(&mut self) {
    let module = self.module;
    self.infer_block(&module.body);
  }

  /// Types of the module-level bindings, in definition order.
  pub fn globals(&self) -> &IndexMap<String, Ty> {
    &self.scope.module_frame().vars
  }

  /// Reports a diagnostic, unless a call is being evaluated: the definition-site pass already
  /// reported whatever the body gets wrong regardless of its arguments.
  fn report(&mut self, diagnostic: Diagnostic) {
    if self.call_depth == 0 {
      self.diagnostics.push(diagnostic);
    }
  }

  fn error(&mut self, code: &str, message: String, span: TextRange) {
    self.report(Diagnostic::error(code, message, span));
  }

  /// Infers a block and returns the type it returns (`None` when it falls off the end).
  fn infer_block(&mut self, stmts: &'m [Stmt]) -> Ty {
    let mut saw_unsupported = false;
    for stmt in stmts {
      match stmt {
        Stmt::Assign { target, value } => {
          let ty = self.infer_expr(*value);
          match target {
            AssignTarget::Name(name) => self.scope.define(name, ty),
            AssignTarget::Attribute { object, attr } => self.assign_attribute(*object, attr, ty),
          }
        }
        Stmt::FunctionDef(def) => {
          let ty = self.infer_function_def(def);
          self.scope.define(&def.name, ty);
        }
        Stmt::ClassDef(def) => {
          self.scope.push(Frame::default());
          self.infer_block(&def.body);
          let attrs = self.scope.pop().vars;
          let id = self.classes.len();
          self.classes.push(ClassInfo { attrs });
          let name = def.name.clone();
          self.scope.define(&def.name, Ty::Class { id, name });
        }
        Stmt::Return { value } => {
          return value.map_or(Ty::None, |value| self.infer_expr(value));
        }
        Stmt::Expr(expr) => {
          self.infer_expr(*expr);
        }
        Stmt::Unsupported { .. } => saw_unsupported = true,
      }
    }
    // An unmodelled statement (e.g. `if`) may contain a `return` we did not see.
    if saw_unsupported {
      Ty::Unknown
    } else {
      Ty::None
    }
  }

  /// Infers a definition on its own: parameters start unconstrained and pick up duck constraints
  /// from how the body uses them.
  fn infer_function_def(&mut self, def: &'m FunctionDef) -> Ty {
    let id = self.functions.len();
    self.functions.push(def);

    let params = def.params.iter().map(|param| param.name.as_str());
    self.scope.push(Frame::for_definition(params));
    let ret = self.infer_block(&def.body);
    let frame = self.scope.pop();

    Ty::Function {
      id,
      params: def
        .params
        .iter()
        .map(|param| (param.name.clone(), frame.param_constraint(&param.name)))
        .collect(),
      ret: Box::new(ret),
    }
  }

  fn assign_attribute(&mut self, object: ExprId, attr: &str, ty: Ty) {
    // Only `name.attr = value` on a known instance is tracked for now.
    if let Expr::Name(name) = &self.module.exprs[object]
      && let Some(Ty::Instance { attrs, .. }) = self.scope.lookup_mut(name)
    {
      attrs.insert(attr.to_string(), ty);
    }
  }

  fn infer_expr(&mut self, id: ExprId) -> Ty {
    let module = self.module;
    let ty = match &module.exprs[id] {
      Expr::Int(value) => Ty::Int(Some(*value)),
      Expr::Float(value) => Ty::Float(Some(*value)),
      Expr::Str(value) => Ty::Str(Some(value.clone())),
      Expr::Bool(value) => Ty::Bool(Some(*value)),
      Expr::None => Ty::None,
      // Builtins and imports are not modelled yet, so an unresolved name is not an error.
      Expr::Name(name) => self.scope.lookup(name).cloned().unwrap_or(Ty::Unknown),
      Expr::Attribute { object, attr } => {
        let object_ty = self.infer_expr(*object);
        let constrained = match &module.exprs[*object] {
          Expr::Name(name) => self.scope.constrain_param(name, attr),
          _ => None,
        };
        constrained.unwrap_or_else(|| self.attribute_ty(&object_ty, attr, module.span(id)))
      }
      Expr::Call { callee, args } => self.infer_call(id, *callee, args),
      Expr::Binary { op, lhs, rhs } => {
        let lhs = self.infer_expr(*lhs);
        let rhs = self.infer_expr(*rhs);
        self.infer_binary(*op, &lhs, &rhs, module.span(id))
      }
      Expr::Unsupported => Ty::Unknown,
    };
    if self.call_depth == 0 {
      self.expr_tys.insert(id, ty.clone());
    }
    ty
  }

  fn attribute_ty(&mut self, object: &Ty, attr: &str, span: TextRange) -> Ty {
    match object {
      Ty::Instance { class, name, attrs } => {
        if let Some(ty) = attrs.get(attr) {
          return ty.clone();
        }
        match self.classes[*class].attrs.get(attr) {
          // TODO: bound methods. Until then a method reached through an instance is unknown.
          Some(Ty::Function { .. }) => Ty::Unknown,
          Some(ty) => ty.clone(),
          None => {
            self.error(
              "type::missing-attribute",
              format!("`{name}` has no attribute `{attr}`"),
              span,
            );
            Ty::Error
          }
        }
      }
      Ty::Duck(attrs) => attrs.get(attr).cloned().unwrap_or(Ty::Unknown),
      // TODO: attributes of builtin types and of classes themselves.
      _ => Ty::Unknown,
    }
  }
}
