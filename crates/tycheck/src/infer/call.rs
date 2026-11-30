//! Calls: checking arguments against the callee's duck constraints, then re-evaluating its body
//! with the argument types.

use diagnostics::Diagnostic;
use hir::{Expr, ExprId, Param};
use indexmap::IndexMap;

use super::{FnCtx, TyCheck};
use crate::scope::Frame;
use crate::ty::{ClassId, FuncId, Ty};

/// Bound on nested call evaluation, so recursive functions terminate.
const MAX_CALL_DEPTH: u32 = 32;

impl<'m> TyCheck<'m> {
  pub(super) fn infer_call(&mut self, call: ExprId, callee: ExprId, args: &[ExprId]) -> Ty {
    let module = self.module;

    if let Expr::Name(name) = &module.exprs[callee]
      && self.scope.lookup(name).is_none()
      && let Some(ty) = self.infer_builtin_call(name, args)
    {
      return ty;
    }

    let callee_ty = self.infer_expr(callee);
    let arg_tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();

    match callee_ty {
      Ty::Function { id, params, ret } => {
        let def = self.functions[id];
        if !self.check_args(call, &def.name, id, &def.params, &params, args, &arg_tys) {
          return *ret;
        }
        self.eval_call(id, arg_tys).map_or(*ret, |(ret, _)| ret)
      }
      Ty::Class { id, name } => self.instantiate(call, id, name, args, arg_tys),
      _ => Ty::Unknown,
    }
  }

  /// The few builtins the checker understands. `None` when `name(args)` is not one of them.
  fn infer_builtin_call(&mut self, name: &str, args: &[ExprId]) -> Option<Ty> {
    let module = self.module;
    match (name, args) {
      // `reveal_type(expr)` reports the inferred type, as in other Python type checkers.
      ("reveal_type", [arg]) => {
        let ty = self.infer_expr(*arg);
        self.report(Diagnostic::information(
          "reveal::type",
          format!("revealed type: `{ty}`"),
          module.span(*arg),
        ));
        Some(ty)
      }
      ("hasattr", [object, attr]) => {
        let object_ty = self.infer_expr(*object);
        self.infer_expr(*attr);
        let known = match &module.exprs[*attr] {
          Expr::Str(attr) => self.has_attribute(&object_ty, attr),
          _ => None,
        };
        Some(Ty::Bool(known))
      }
      ("isinstance", [object, class]) => {
        let object_ty = self.infer_expr(*object);
        let class_ty = self.infer_expr(*class);
        let known = match (&object_ty, &class_ty) {
          (Ty::Instance { class, .. }, Ty::Class { id, .. }) if class == id => Some(true),
          // Without modelling inheritance, a class with bases may be a subclass of anything.
          (Ty::Instance { class, .. }, Ty::Class { .. }) if !self.classes[*class].has_bases => {
            Some(false)
          }
          _ => None,
        };
        Some(Ty::Bool(known))
      }
      _ => None,
    }
  }

  /// Why `actual` cannot be passed where `required` is expected, or `None` if it can.
  fn constraint_violation(&self, actual: &Ty, required: &Ty) -> Option<String> {
    // A value that may be several things must be acceptable as each of them.
    if let Ty::Union(members) = actual {
      return members.iter().find_map(|member| {
        let reason = self.constraint_violation(member, required)?;
        Some(format!("{reason} when it is `{member}`"))
      });
    }
    match required {
      Ty::Union(alternatives) => {
        let mut reason = None;
        for alternative in alternatives {
          let violation = self.constraint_violation(actual, alternative)?;
          // Explain the structural alternative rather than "expected `None`".
          if reason.is_none() || *alternative != Ty::None {
            reason = Some(violation);
          }
        }
        reason
      }
      Ty::None => match actual.is_none() {
        Some(false) => Some("expected `None`".to_string()),
        _ => None,
      },
      Ty::Duck(attrs) => {
        for (name, attr) in attrs.iter().filter(|(_, attr)| attr.required) {
          let has = match actual {
            Ty::None => Some(false),
            // TODO: check builtin types once their attributes are modelled (typeshed).
            _ => self.has_attribute(actual, name),
          };
          match has {
            Some(false) => return Some(format!("missing attribute `{name}`")),
            Some(true) => {
              let actual_attr = self.lookup_attribute(actual, name).unwrap_or(Ty::Unknown);
              if let Some(reason) = self.constraint_violation(&actual_attr, &attr.ty) {
                return Some(format!("attribute `{name}`: {reason}"));
              }
            }
            None => {}
          }
        }
        None
      }
      _ => None,
    }
  }

  /// Checks arity and duck constraints. `params` / `constraints` exclude a bound `self`.
  #[allow(clippy::too_many_arguments)]
  fn check_args(
    &mut self,
    call: ExprId,
    callee_name: &str,
    func: FuncId,
    params: &[Param],
    constraints: &[(String, Ty)],
    args: &[ExprId],
    arg_tys: &[Ty],
  ) -> bool {
    let module = self.module;
    let def = self.functions[func];

    let required = params.iter().filter(|param| !param.has_default).count();
    let arity_ok = def.has_extra_params || (required..=params.len()).contains(&args.len());
    if !arity_ok {
      let expected = if required == params.len() {
        format!("{required}")
      } else {
        format!("{required} to {}", params.len())
      };
      self.report(
        Diagnostic::error(
          "type::arity",
          format!(
            "`{callee_name}` takes {expected} positional argument(s) but {} were given",
            args.len()
          ),
          module.span(call),
        )
        .with_label(def.name_span, "defined here"),
      );
      return false;
    }

    let mut ok = true;
    for (((param, (_, constraint)), arg), arg_ty) in
      params.iter().zip(constraints).zip(args).zip(arg_tys)
    {
      // Handing one of our own parameters to the callee: its requirements become ours.
      if let (Expr::Name(name), Ty::Duck(required)) = (&module.exprs[*arg], constraint) {
        self.scope.propagate_constraint(name, required);
      }
      if let Some(reason) = self.constraint_violation(arg_ty, constraint) {
        ok = false;
        self.report(
          Diagnostic::error(
            "type::duck-constraint",
            format!("`{arg_ty}` cannot be passed as `{}`: {reason}", param.name),
            module.span(*arg),
          )
          .with_label(
            param.span,
            format!(
              "`{callee_name}` requires `{}` to be `{constraint}`",
              param.name
            ),
          ),
        );
      }
    }
    ok
  }

  /// Evaluates the body of `func` with parameters bound to `args`. Returns the returned type and
  /// the final frame, or `None` when the depth limit is hit.
  fn eval_call(&mut self, func: FuncId, args: Vec<Ty>) -> Option<(Ty, Frame)> {
    if self.call_depth >= MAX_CALL_DEPTH {
      return None;
    }
    let def = self.functions[func];

    let mut frame = Frame::default();
    let mut args = args.into_iter();
    for param in &def.params {
      // A parameter without an argument takes its default, which is not evaluated yet.
      let ty = args.next().unwrap_or(Ty::Unknown);
      frame.vars.insert(param.name.clone(), ty);
    }

    // TODO: closures. The body only sees the module scope and its own parameters for now.
    let saved = self.scope.enter_call();
    self.call_depth += 1;
    let (ctx, frame) = self.infer_body(def, FnCtx::default(), frame);
    self.call_depth -= 1;
    self.scope.exit_call(saved);

    Some((ctx.return_ty(), frame))
  }

  /// `Class(args)`: runs `__init__` on a fresh instance to learn its attributes.
  fn instantiate(
    &mut self,
    call: ExprId,
    class: ClassId,
    name: String,
    args: &[ExprId],
    arg_tys: Vec<Ty>,
  ) -> Ty {
    let instance = Ty::Instance {
      class,
      name: name.clone(),
      attrs: IndexMap::new(),
    };
    let init = self.classes[class].attrs.get("__init__").cloned();
    let Some(Ty::Function { id, params, .. }) = init else {
      if init.is_none() && !args.is_empty() && !self.classes[class].has_bases {
        self.error(
          "type::arity",
          format!("`{name}` takes no arguments but {} were given", args.len()),
          self.module.span(call),
        );
      }
      return instance;
    };

    let def = self.functions[id];
    let Some(self_param) = def.params.first() else {
      return instance;
    };
    if !self.check_args(
      call,
      &name,
      id,
      &def.params[1..],
      &params[1..],
      args,
      &arg_tys,
    ) {
      return instance;
    }
    let mut call_args = vec![instance.clone()];
    call_args.extend(arg_tys);
    match self.eval_call(id, call_args) {
      Some((_, mut frame)) => frame.vars.swap_remove(&self_param.name).unwrap_or(instance),
      None => instance,
    }
  }
}
