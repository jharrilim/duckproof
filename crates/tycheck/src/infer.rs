//! Type inference. Like duckstruct's, it doubles as a partial evaluator: literals keep their
//! values, operators fold, a condition with a known value selects its branch, and a call
//! re-evaluates the callee's body with the argument types so the result is as precise as the
//! inputs.

mod call;
mod collections;
mod flow;
mod ops;

use diagnostics::{Diagnostic, DiagnosticBundle, TextRange};
use hir::{AssignTarget, BoolOp, Expr, ExprId, FunctionDef, Module, ParamKind, Stmt};
use indexmap::IndexMap;
use la_arena::ArenaMap;

use crate::scope::{Frame, Scope};
use crate::signature::{Signature, SignatureParam};
use crate::ty::Ty;

pub(crate) struct ClassInfo {
  /// Class-level attributes and methods.
  pub attrs: IndexMap<String, Ty>,
  /// Has base classes, which are not modelled: it may have attributes we cannot see.
  pub has_bases: bool,
}

/// Whether control continues past a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
  Next,
  /// Left through `return`, `raise`, `break` or `continue`.
  Exit,
}

/// What the function being inferred has done across all of its paths so far.
#[derive(Default)]
struct FnCtx {
  /// Parameters whose constraints are being collected (empty when evaluating a call).
  params: Vec<String>,
  /// Join of the types returned so far.
  ret: Option<Ty>,
  /// Join, over the paths that returned so far, of the constraint each placed on each parameter.
  /// A parameter is only required to provide what every returning path used.
  constraints: Option<Vec<Ty>>,
  /// An unmodelled statement was seen; it may return or bind anything.
  saw_unsupported: bool,
  /// Join of the function's own frame at each point it returned: its local state on exit.
  exit_frame: Option<Frame>,
}

impl FnCtx {
  fn return_ty(&self) -> Ty {
    match &self.ret {
      Some(ret) if !self.saw_unsupported => ret.clone(),
      // No path returns (it always raises), or we cannot see every `return`.
      _ => Ty::Unknown,
    }
  }
}

pub struct TyCheck<'m> {
  module: &'m Module,
  pub diagnostics: DiagnosticBundle,
  /// Type of every expression as seen from its definition site (for hover / inlay hints).
  pub expr_tys: ArenaMap<ExprId, Ty>,
  /// Inferred signature of every function definition.
  pub signatures: Vec<Signature>,
  /// Names of the classes and functions enclosing the definition being inferred.
  qualname: Vec<String>,
  functions: Vec<&'m FunctionDef>,
  classes: Vec<ClassInfo>,
  /// State of the control-flow path being inferred.
  scope: Scope,
  /// Innermost last; `fn_stack[0]` is the module body.
  fn_stack: Vec<FnCtx>,
  /// For each enclosing loop, the path states that left its body through `break` / `continue`.
  loop_exits: Vec<Vec<Scope>>,
  /// Greater than zero while a function body is being re-evaluated for a call.
  call_depth: u32,
  /// Greater than zero during a pass whose diagnostics a later pass will repeat.
  quiet: u32,
}

impl<'m> TyCheck<'m> {
  pub fn new(module: &'m Module) -> Self {
    Self {
      module,
      diagnostics: DiagnosticBundle::default(),
      expr_tys: ArenaMap::default(),
      signatures: Vec::new(),
      qualname: Vec::new(),
      functions: Vec::new(),
      classes: Vec::new(),
      scope: Scope::default(),
      fn_stack: Vec::new(),
      loop_exits: Vec::new(),
      call_depth: 0,
      quiet: 0,
    }
  }

  pub fn infer(&mut self) {
    let module = self.module;
    self.fn_stack.push(FnCtx::default());
    self.infer_block(&module.body);
    self.fn_stack.pop();
  }

  /// Types of the module-level bindings, in definition order.
  pub fn globals(&self) -> &IndexMap<String, Ty> {
    &self.scope.module_frame().vars
  }

  /// Reports a diagnostic, unless a call is being evaluated: the definition-site pass already
  /// reported whatever the body gets wrong regardless of its arguments.
  fn report(&mut self, diagnostic: Diagnostic) {
    if self.call_depth == 0 && self.quiet == 0 {
      self.diagnostics.push(diagnostic);
    }
  }

  fn error(&mut self, code: &str, message: String, span: TextRange) {
    self.report(Diagnostic::error(code, message, span));
  }

  fn infer_block(&mut self, stmts: &'m [Stmt]) -> Flow {
    for stmt in stmts {
      if self.infer_stmt(stmt) == Flow::Exit {
        // Whatever follows is unreachable on this path.
        return Flow::Exit;
      }
    }
    Flow::Next
  }

  fn infer_stmt(&mut self, stmt: &'m Stmt) -> Flow {
    match stmt {
      Stmt::Assign { target, value } => {
        let ty = self.infer_expr(*value);
        self.assign(target, ty);
      }
      Stmt::FunctionDef(def) => {
        let ty = self.infer_function_def(def);
        // A decorator may replace the function with anything.
        let ty = if def.is_decorated { Ty::Unknown } else { ty };
        self.scope.define(&def.name, ty);
      }
      Stmt::ClassDef(def) => {
        self.scope.push(Frame::default());
        self.qualname.push(def.name.clone());
        self.infer_block(&def.body);
        self.qualname.pop();
        let attrs = self.scope.pop().vars;
        let id = self.classes.len();
        self.classes.push(ClassInfo {
          attrs,
          has_bases: def.has_bases,
        });
        let name = def.name.clone();
        // A decorator may replace the class, or (like `dataclass`) give it methods we cannot see.
        let ty = if def.is_decorated {
          Ty::Unknown
        } else {
          Ty::Class { id, name }
        };
        self.scope.define(&def.name, ty);
      }
      Stmt::Return { value } => {
        let ty = value.map_or(Ty::None, |value| self.infer_expr(value));
        self.record_return(ty);
        return Flow::Exit;
      }
      Stmt::Raise { value } => {
        if let Some(value) = value {
          self.infer_expr(*value);
        }
        // A path that raises does not complete, so it says nothing about what callers must
        // provide for the function to work.
        return Flow::Exit;
      }
      Stmt::If { test, body, orelse } => return self.infer_if(*test, body, orelse),
      Stmt::While { test, body } => self.infer_while(*test, body),
      Stmt::For { target, iter, body } => self.infer_for(target, *iter, body),
      Stmt::Break | Stmt::Continue => {
        if let Some(exits) = self.loop_exits.last_mut() {
          exits.push(self.scope.clone());
        }
        return Flow::Exit;
      }
      Stmt::Pass => {}
      Stmt::Expr(expr) => {
        self.infer_expr(*expr);
      }
      Stmt::Unsupported { binds, .. } => {
        if let Some(ctx) = self.fn_stack.last_mut() {
          ctx.saw_unsupported = true;
        }
        // The statement still runs: whatever it may rebind or mutate is no longer what we knew.
        for name in binds {
          self.scope.define(name, Ty::Unknown);
        }
      }
    }
    Flow::Next
  }

  /// Records that the current path returns `ty`, along with what it required of each parameter.
  fn record_return(&mut self, ty: Ty) {
    let frame = self.scope.current_frame();
    let Some(ctx) = self.fn_stack.last_mut() else {
      return;
    };
    ctx.ret = Some(match &ctx.ret {
      Some(ret) => ret.join(&ty),
      None => ty,
    });
    let path: Vec<Ty> = ctx
      .params
      .iter()
      .map(|param| frame.param_constraint(param))
      .collect();
    ctx.constraints = Some(match &ctx.constraints {
      Some(constraints) => constraints
        .iter()
        .zip(&path)
        .map(|(a, b)| a.join_constraint(b))
        .collect(),
      None => path,
    });
    let frame = frame.clone();
    match &mut ctx.exit_frame {
      Some(exit) => exit.merge(frame),
      None => ctx.exit_frame = Some(frame),
    }
  }

  /// Binds `target` to a value of type `ty`.
  fn assign(&mut self, target: &'m AssignTarget, ty: Ty) {
    match target {
      AssignTarget::Name(name) => self.scope.define(name, ty),
      AssignTarget::Attribute { object, attr } => self.assign_attribute(*object, attr, ty),
      AssignTarget::Subscript { object, index } => {
        let object_ty = self.infer_expr(*object);
        let index_ty = self.infer_expr(*index);
        self.assign_item(*object, &object_ty, index_ty, ty);
      }
      AssignTarget::Tuple(names) => {
        for (name, ty) in names.iter().zip(ty.unpack(names.len())) {
          self.scope.define(name, ty);
        }
      }
    }
  }

  /// Infers a function body in a fresh frame, returning what its paths did and the state of its
  /// frame on return (joined over every `return`).
  fn infer_body(&mut self, def: &'m FunctionDef, ctx: FnCtx, frame: Frame) -> (FnCtx, Frame) {
    self.fn_stack.push(ctx);
    self.scope.push(frame);
    // Loops of the caller are not ours to `break` out of.
    let loop_exits = std::mem::take(&mut self.loop_exits);
    if self.infer_block(&def.body) == Flow::Next {
      // Falling off the end returns `None`.
      self.record_return(Ty::None);
    }
    self.loop_exits = loop_exits;
    let last = self.scope.pop();
    let mut ctx = self.fn_stack.pop().unwrap();
    // No path returns only when every path raises.
    let frame = ctx.exit_frame.take().unwrap_or(last);
    (ctx, frame)
  }

  /// Infers a definition on its own: parameters start unconstrained and pick up duck constraints
  /// from how the body uses them.
  fn infer_function_def(&mut self, def: &'m FunctionDef) -> Ty {
    let id = self.functions.len();
    self.functions.push(def);

    let ctx = FnCtx {
      params: def.params.iter().map(|param| param.name.clone()).collect(),
      ..FnCtx::default()
    };
    let frame = Frame::for_definition(def.params.iter().map(|param| param.name.as_str()));
    self.qualname.push(format!("{}.<locals>", def.name));
    let (ctx, _) = self.infer_body(def, ctx, frame);
    self.qualname.pop();

    let mut constraints = ctx.constraints.clone().unwrap_or_default().into_iter();
    let params: Vec<(String, Ty)> = def
      .params
      .iter()
      .map(|param| {
        let constraint = constraints.next().unwrap_or(Ty::Unknown);
        (param.name.clone(), constraint)
      })
      .collect();
    // Calling a generator or coroutine function does not give what its body returns.
    // TODO: generator and coroutine types.
    let ret = if def.is_deferred {
      Ty::Unknown
    } else {
      ctx.return_ty()
    };

    // Record the definition-site view only: not re-evaluations for a call, nor passes that
    // will be repeated.
    if self.call_depth == 0 && self.quiet == 0 {
      let mut name = self.qualname.join(".");
      if !name.is_empty() {
        name.push('.');
      }
      name.push_str(&def.name);
      let signature = Signature {
        name,
        span: def.name_span,
        params: def
          .params
          .iter()
          .zip(&params)
          .map(|(param, (_, constraint))| SignatureParam {
            name: param.name.clone(),
            constraint: constraint.clone(),
            has_default: param.has_default,
            keyword_only: param.kind == ParamKind::KeywordOnly,
          })
          .collect(),
        has_varargs: def.has_varargs,
        has_kwargs: def.has_kwargs,
        ret: ret.clone(),
      };
      // A definition reached on several paths (e.g. after a branch that returns) is one
      // function; keep its latest signature.
      match self.signatures.iter_mut().find(|s| s.span == def.name_span) {
        Some(existing) => *existing = signature,
        None => self.signatures.push(signature),
      }
    }

    Ty::Function {
      id,
      params,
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
        self.infer_attribute(id, *object, &object_ty, attr)
      }
      Expr::Call {
        callee,
        args,
        keywords,
      } => self.infer_call(id, *callee, args, keywords),
      Expr::List(items) => Ty::List(Box::new(self.infer_elements(items))),
      Expr::Set(items) => Ty::Set(Box::new(self.infer_elements(items))),
      Expr::Tuple(items) => Ty::Tuple(items.iter().map(|item| self.infer_expr(*item)).collect()),
      Expr::Dict(items) => {
        let (keys, values): (Vec<ExprId>, Vec<ExprId>) = items.iter().copied().unzip();
        // Evaluate in source order: key, value, key, value.
        let mut key_tys = Vec::new();
        let mut value_tys = Vec::new();
        for (key, value) in keys.into_iter().zip(values) {
          key_tys.push(self.infer_expr(key));
          value_tys.push(self.infer_expr(value));
        }
        Ty::Dict {
          key: Box::new(collections::element_of(key_tys)),
          value: Box::new(collections::element_of(value_tys)),
        }
      }
      Expr::Subscript { object, index } => {
        let object_ty = self.infer_expr(*object);
        let index_ty = self.infer_expr(*index);
        self.infer_subscript(&object_ty, &index_ty, module.span(id))
      }
      Expr::Binary { op, lhs, rhs } => {
        let lhs = self.infer_expr(*lhs);
        let rhs = self.infer_expr(*rhs);
        self.infer_binary(*op, &lhs, &rhs, module.span(id))
      }
      Expr::Unary { op, operand } => {
        let operand = self.infer_expr(*operand);
        ops::infer_unary(*op, &operand)
      }
      Expr::Compare { op, lhs, rhs } => {
        let lhs = self.infer_expr(*lhs);
        let rhs = self.infer_expr(*rhs);
        ops::infer_compare(*op, &lhs, &rhs)
      }
      Expr::BoolOp { op, lhs, rhs } => {
        // `and` evaluates its right side only when the left is truthy; `or` when it is falsy.
        let rhs_when = *op == BoolOp::And;
        let (lhs, rhs) = (*lhs, *rhs);
        let lhs_ty = self.infer_expr(lhs);
        match lhs_ty.truthiness() {
          Some(truth) if truth == rhs_when => self.infer_expr(rhs),
          Some(_) => lhs_ty,
          None if rhs_when => {
            self.infer_either(lhs, |this| this.infer_expr(rhs), |_| lhs_ty.clone())
          }
          None => self.infer_either(lhs, |_| lhs_ty.clone(), |this| this.infer_expr(rhs)),
        }
      }
      Expr::IfExp { test, body, orelse } => {
        let (test, body, orelse) = (*test, *body, *orelse);
        match self.infer_expr(test).truthiness() {
          Some(true) => self.infer_expr(body),
          Some(false) => self.infer_expr(orelse),
          None => self.infer_either(
            test,
            |this| this.infer_expr(body),
            |this| this.infer_expr(orelse),
          ),
        }
      }
      Expr::Suspend(value) => {
        if let Some(value) = value {
          self.infer_expr(*value);
        }
        Ty::Unknown
      }
      Expr::Unsupported => Ty::Unknown,
    };
    if self.call_depth == 0 {
      self.expr_tys.insert(id, ty.clone());
    }
    ty
  }

  /// The type of `object.attr`, where `object` (already inferred as `object_ty`) is the
  /// expression the attribute is read from. Reading from a parameter constrains it.
  fn infer_attribute(&mut self, id: ExprId, object: ExprId, object_ty: &Ty, attr: &str) -> Ty {
    let constrained = match &self.module.exprs[object] {
      Expr::Name(name) => self.scope.constrain_param(name, attr),
      _ => None,
    };
    constrained.unwrap_or_else(|| self.attribute_ty(object_ty, attr, self.module.span(id)))
  }

  /// Whether `object` has attribute `attr`, when that is certain either way.
  fn has_attribute(&self, object: &Ty, attr: &str) -> Option<bool> {
    match object {
      Ty::Instance { class, attrs, .. } => {
        let class = &self.classes[*class];
        if attrs.contains_key(attr) || class.attrs.contains_key(attr) {
          Some(true)
        } else if class.has_bases {
          None
        } else {
          Some(false)
        }
      }
      _ => None,
    }
  }

  /// The type of `object.attr`, or `None` when `object` certainly has no such attribute.
  fn lookup_attribute(&self, object: &Ty, attr: &str) -> Option<Ty> {
    match object {
      Ty::Instance { class, attrs, .. } => {
        if let Some(ty) = attrs.get(attr) {
          return Some(ty.clone());
        }
        match self.classes[*class].attrs.get(attr) {
          Some(function @ Ty::Function { .. }) => Some(Ty::BoundMethod {
            receiver: Box::new(object.clone()),
            function: Box::new(function.clone()),
          }),
          Some(ty) => Some(ty.clone()),
          None if self.classes[*class].has_bases => Some(Ty::Unknown),
          None => None,
        }
      }
      Ty::Duck(attrs) => Some(attrs.get(attr).map_or(Ty::Unknown, |attr| attr.ty.clone())),
      Ty::Union(members) => {
        let found: Vec<Ty> = members
          .iter()
          .filter_map(|member| self.lookup_attribute(member, attr))
          .collect();
        if found.is_empty() {
          None
        } else if found.len() < members.len() {
          // Missing on some paths only. Paths are often correlated in ways we do not track, so
          // this is not reported.
          Some(Ty::Unknown)
        } else {
          Some(Ty::union(found))
        }
      }
      // TODO: attributes of builtin types and of classes themselves.
      _ => Some(Ty::Unknown),
    }
  }

  fn attribute_ty(&mut self, object: &Ty, attr: &str, span: TextRange) -> Ty {
    self.lookup_attribute(object, attr).unwrap_or_else(|| {
      self.error(
        "type::missing-attribute",
        format!("`{object}` has no attribute `{attr}`"),
        span,
      );
      Ty::Error
    })
  }
}
