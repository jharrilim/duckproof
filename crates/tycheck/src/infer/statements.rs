//! The simple statements, and a `def` where it is run (7, 8.7). Those that run a body are in
//! `flow.rs`, and `class` in `class_def.rs`.

use crate::scope::TestedClass;
use super::uses::Need;
use super::*;

impl<'m> TyCheck<'m> {
  /// `target = value`, `target: T = value`, and `target op= value` (7.2).
  pub(super) fn infer_assign(
    &mut self,
    target: &'m AssignTarget,
    value: ExprId,
    augmented: bool,
    annotation: Option<&'m Annotation>,
  ) -> Flow {
    // `x += y` may be answered by `__iadd__`, so it does not show that `x` has `__add__`.
    self.usage.augmented = augmented.then_some(self.here(value));
    if matches!(target, AssignTarget::Tuple { .. }) {
      self.runs_through(value);
    }
    // What is put in a slice of a list is gone through there and then.
    let into_slice = self.is_slice_of_list(target);
    if into_slice {
      self.usage.consumed_now = Some(self.here(value));
      self.runs_through(value);
    }
    let ty = self.infer_expr(value);
    self.usage.augmented = None;
    if let AssignTarget::Name(name) = target {
      self.note_value_origin(name, value, &ty);
      if ty == Ty::External {
        self.note_late_value(name, value);
      }
    }
    // Working it out raised: nothing is assigned.
    if self.raising.stopped.is_some() {
      return Flow::Exit;
    }
    let ty = if into_slice { self.put_in_slice(value, ty) } else { ty };
    // `target: T = value`: the value is what it is, whatever it is declared to be.
    if let Some(annotation) = annotation {
      self.declare_attribute(target, annotation);
      let declared = self.resolve(self.current, annotation);
      // Of a descriptor a class holds, the annotation says what reading it gives (3.3.2.2).
      let read_through = is_property(&ty) || self.has_own_get(&ty) || self.stub_descriptor(&ty);
      if !read_through && !self.reads_declared_any(value) && self.fits(&ty, &declared) == Some(false) {
        let message = format!(
          "`{}` is assigned to a name declared `{annotation}`",
          self.show(&ty)
        );
        self.report(Diagnostic::new(
          Rule::Annotation,
          message,
          self.module.span(value),
        ));
      }
    }
    // Another name for a parameter (`q = p`): what the body does through it, it does to
    // the parameter. Anything else that holds a parameter can be used to set attributes
    // on it without the checker seeing which parameter they land on.
    if let (AssignTarget::Name(name), Expr::Name(param), false, None) =
      (target, &self.module.exprs[value], augmented, annotation)
      && self.scope.is_open_param(param)
    {
      self.assign(target, ty);
      self.scope.copy_class_tests(param, name);
      if !self.scope.alias(name, param) {
        self.note_alias(value);
      }
      return Flow::Next;
    }
    self.note_alias(value);
    // Unpacking a parameter iterates over it.
    if let (AssignTarget::Tuple { .. }, Expr::Name(name)) = (target, &self.module.exprs[value]) {
      if self.scope.constrain_param_elements(name, &Ty::External) {
        self.note_use(value, Need::Iterate);
      }
      self.go_through(name, value, true);
    }
    if matches!(target, AssignTarget::Tuple { .. }) {
      self.cannot_go_through(value, &ty);
    }
    // `C.n += 1`: the attribute updated from itself with a value written out.
    self.usage.plain_update = match (target, &self.module.exprs[value]) {
      (AssignTarget::Attribute { attr, .. }, Expr::Binary { rhs, .. })
        if augmented
          && matches!(
            self.module.exprs[*rhs],
            Expr::Int(_) | Expr::Float(_) | Expr::Str(_)
          ) =>
      {
        Some(attr.clone())
      }
      _ => None,
    };
    self.usage.item_read = augmented;
    self.assign(target, ty);
    self.usage.item_read = false;
    self.usage.plain_update = None;
    if let (AssignTarget::Name(name), false) = (target, augmented) {
      self.note_held_test(name, value);
      // Another name for the same object.
      if let Expr::Name(from) = &self.module.exprs[value] {
        self.scope.copy_class_tests(from, name);
      }
    }
    Flow::Next
  }

  /// A `def` where it is run: what its decorators and defaults give, and what the name is bound to (8.7).
  pub(super) fn infer_def_statement(&mut self, def: &'m hir::FunctionDef) -> Flow {
    // Decorators and defaults are evaluated where the function is defined, in that order.
    let decorators = self.evaluate_decorators(&def.decorators);
    if self.raising.stopped.is_some() {
      return Flow::Exit;
    }
    let defaults = self.evaluate_defaults(&def.params);
    // What the name holds now, in this very body: a property that this definition adds a
    // setter to.
    let previous = self.scope.current_frame().vars.get(def.name.as_str()).cloned();
    // `@mock.patch("module.name")`: in force while the body runs.
    for decorator in &def.decorators {
      if let Expr::Call { callee, .. } = &self.module.exprs[*decorator]
        && let Expr::Call {
          callee: patch,
          args,
          ..
        } = &self.module.exprs[*callee]
      {
        self.note_patch(*patch, args);
      }
    }
    let ty = self.infer_function_def(def);
    self.keep_defaults(&ty, defaults);
    self.bind_decorated(&def.name, ty, decorators, previous);
    Flow::Next
  }

  /// `return` (7.6).
  pub(super) fn infer_return(&mut self, value: Option<ExprId>) -> Flow {
    let ty = value.map_or(Ty::None, |value| self.infer_expr(value));
    // Working it out raised: nothing is returned on this path.
    if self.raising.stopped.is_some() || self.raising.caught.is_some() {
      return Flow::Exit;
    }
    let ty = match value {
      Some(value) => self.of_class_found(value, ty),
      None => ty,
    };
    // On the way out, after the value is worked out.
    self.run_pending(0);
    self.record_return(ty);
    self.abandon();
    Flow::Exit
  }

  /// `ty`, what `value` is, handed on to where the name it was held under is not: an object of which
  /// nothing is known but the library class `isinstance` found it to be of on this path is of that class
  /// there too (3.1: its type goes with the object). It may be of a subclass, as one declared to be of a
  /// class may.
  fn of_class_found(&self, value: ExprId, ty: Ty) -> Ty {
    match (&self.module.exprs[value], ty) {
      (Expr::Name(name), Ty::External) if !self.assigned.class_reassigned => match self.scope.stub_test(name) {
        Some(TestedClass::Library(stub)) if self.stdlib.makes_instances_of(stub.id) && !stands_for_others(&stub.name) => {
          Ty::StubInstance(stub.clone(), Vec::new()).declared()
        }
        _ => Ty::External,
      },
      (Expr::Tuple(items), Ty::Tuple(tys)) if items.len() == tys.len() => {
        Ty::Tuple(items.iter().zip(tys).map(|(item, ty)| self.of_class_found(*item, ty)).collect())
      }
      (_, ty) => ty,
    }
  }

  /// `raise` (7.8).
  pub(super) fn infer_raise(&mut self, value: Option<ExprId>, asserted: bool) -> Flow {
    let raised = value.map(|value| (value, self.infer_expr(value)));
    // Working out what to raise raised something else.
    if self.raising.stopped.is_some() {
      return Flow::Exit;
    }
    if let Some((value, ty)) = raised
      && !asserted
    {
      self.raises_no_exception(value, &ty);
    }
    if self.raising.raised.is_some() {
      let kind = match value {
        Some(value) => {
          let class = match &self.module.exprs[value] {
            Expr::Call { callee, .. } => *callee,
            _ => value,
          };
          if self.names_builtin(class, "AttributeError") {
            Raised::AttributeError
          } else if NOT_ATTRIBUTE_ERRORS
            .iter()
            .any(|name| self.names_builtin(class, name))
          {
            Raised::Other
          } else {
            Raised::Maybe
          }
        }
        None => Raised::Maybe,
      };
      if let Some(raised) = &mut self.raising.raised {
        raised.push(kind);
      }
    }
    self.raise_here();
    Flow::Exit
  }

  /// `break` or `continue` (7.9, 7.10): this path goes no further in the body of the loop.
  pub(super) fn leave_round(&mut self, breaks: bool) -> Flow {
    if let Some(outside) = self.ways_out.loop_pending.last() {
      self.run_pending(*outside);
    }
    if let Some(exits) = self.ways_out.loop_exits.last_mut() {
      exits.push((self.scope.clone(), breaks));
    }
    self.abandon();
    Flow::Exit
  }

  /// `del` (7.5).
  pub(super) fn infer_delete(&mut self, targets: &'m [DeleteTarget]) {
    for target in targets {
      match target {
        // Unbound, as it has to be first: `del` of a variable not bound raises.
        DeleteTarget::Name(id) => {
          if let Expr::Name(name) = &self.module.exprs[*id] {
            self.check_bound(name, *id, "deleted");
            self.scope.unbind(name);
          }
        }
        DeleteTarget::Attribute(object, attr) => {
          let object_ty = self.infer_expr(*object);
          self.delete_attribute(*object, &object_ty, attr);
        }
        DeleteTarget::Item(object, index) => {
          let object_ty = self.infer_expr(*object);
          let index_ty = self.infer_expr(*index);
          self.require_dunder(*object, "__delitem__");
          let at = self.module.span(*object).cover(self.module.span(*index));
          if self.takes_what_is_not_there(&object_ty, "__delitem__", std::slice::from_ref(&index_ty), at) {
            continue;
          }
          self.note_size_change(*object, &object_ty, "__delitem__", std::slice::from_ref(&index_ty), &[*index], at);
          if !self.refuses_change(&object_ty, "__delitem__", false, at) {
            self.delete_item(*object, &object_ty, index_ty);
          }
        }
        DeleteTarget::Slice {
          object,
          start,
          stop,
          step,
        } => {
          let object_ty = self.infer_expr(*object);
          self.require_dunder(*object, "__delitem__");
          if !self.refuses_change(&object_ty, "__delitem__", true, self.module.span(*object)) {
            self.delete_slice(*object, *object, &object_ty, [*start, *stop, *step]);
          }
        }
      }
    }
  }

  /// An expression on its own (7.1): a call that never returns, one of the project's that raises on every
  /// path or one the standard library declares `NoReturn` (`sys.exit()`), ends the path.
  pub(super) fn infer_expression_statement(&mut self, expr: ExprId) -> Flow {
    self.coroutines.made = None;
    let ty = self.infer_expr(expr);
    self.note_dropped(expr, &ty);
    if self.raising.stopped.is_some() {
      return Flow::Exit;
    }
    if ty == Ty::Never {
      self.raise_here();
      return Flow::Exit;
    }
    self.last_call.unfollowed =
      ty == Ty::External && matches!(self.module.exprs[expr], Expr::Call { .. });
    Flow::Next
  }
}

/// Whether a class of the library is one the checker holds objects of in a way of its own (`builtins.str`),
/// or an abstract one, whose objects are all of other classes, which have more than it says.
fn stands_for_others(class: &str) -> bool {
  let module = class.rsplit_once('.').map_or("", |(module, _)| module);
  matches!(module, "builtins" | "types" | "typing" | "typing_extensions" | "collections.abc" | "_collections_abc" | "numbers")
}
