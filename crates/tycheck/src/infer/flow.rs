//! Control flow: each branch is inferred on its own copy of the path state, and the copies are
//! joined where the paths meet. Conditions narrow what a path knows.

use hir::{
  AssignTarget, BoolOp, CompareOp, Comprehension, ComprehensionKind, Expr, ExprId, Stmt, UnaryOp,
};

use super::{Flow, TyCheck};
use crate::scope::Scope;
use crate::ty::Ty;

/// Bound on the passes spent looking for a loop's covering state before giving up on precision.
const MAX_LOOP_PASSES: usize = 8;

impl<'m> TyCheck<'m> {
  pub(super) fn infer_if(&mut self, test: ExprId, body: &'m [Stmt], orelse: &'m [Stmt]) -> Flow {
    // A condition whose value is known selects its branch; the other is dead on this path.
    let test_ty = self.infer_expr(test);
    match self.truthiness_of(&test_ty) {
      Some(true) => return self.infer_block(body),
      Some(false) => return self.infer_block(orelse),
      None => {}
    }

    // Which branch runs is not known: neither is reached for certain.
    self.conditional += 1;
    let before = self.scope.clone();
    self.narrow(test, true);
    let then_flow = self.infer_block(body);
    let then_scope = std::mem::replace(&mut self.scope, before);
    self.narrow(test, false);
    let else_flow = self.infer_block(orelse);
    self.conditional -= 1;

    match (then_flow, else_flow) {
      (Flow::Exit, Flow::Exit) => Flow::Exit,
      // Only the `else` path continues, and `self.scope` already is its state.
      (Flow::Exit, Flow::Next) => Flow::Next,
      (Flow::Next, Flow::Exit) => {
        self.scope = then_scope;
        Flow::Next
      }
      (Flow::Next, Flow::Next) => {
        let else_scope = std::mem::replace(&mut self.scope, then_scope);
        self.scope.merge(else_scope);
        Flow::Next
      }
    }
  }

  /// Infers one of two expressions depending on `test`, whose value is not known.
  pub(super) fn infer_either(
    &mut self,
    test: ExprId,
    when_true: impl FnOnce(&mut Self) -> Ty,
    when_false: impl FnOnce(&mut Self) -> Ty,
  ) -> Ty {
    self.conditional += 1;
    let before = self.scope.clone();
    self.narrow(test, true);
    let true_ty = when_true(self);
    let true_scope = std::mem::replace(&mut self.scope, before);
    self.narrow(test, false);
    let false_ty = when_false(self);
    self.conditional -= 1;
    let false_scope = std::mem::replace(&mut self.scope, true_scope);
    self.scope.merge(false_scope);
    self.join(&true_ty, &false_ty)
  }

  pub(super) fn infer_while(&mut self, test: ExprId, body: &'m [Stmt]) {
    let test_ty = self.infer_expr(test);
    if self.truthiness_of(&test_ty) == Some(false) {
      return;
    }
    self.infer_loop(
      |this| {
        this.infer_expr(test);
        this.narrow(test, true);
        this.infer_block(body)
      },
      |_| {},
    );
  }

  pub(super) fn infer_for(&mut self, target: &'m AssignTarget, iter: ExprId, body: &'m [Stmt]) {
    self.infer_for_with(target, iter, &mut |this| this.infer_block(body));
  }

  /// A comprehension is its `for` clauses nested, with the element produced innermost. Its
  /// variables are its own: whatever the names meant before, they mean again afterwards.
  pub(super) fn infer_comprehension(&mut self, comprehension: &'m Comprehension) -> Ty {
    let mut names: Vec<&str> = Vec::new();
    for clause in &comprehension.clauses {
      match &clause.target {
        AssignTarget::Name(name) => names.push(name),
        AssignTarget::Tuple(parts) => names.extend(parts.iter().map(String::as_str)),
        _ => {}
      }
    }
    let hidden = self.scope.hide_locals(&names);
    let mut produced = (Ty::Never, Ty::Never);
    if comprehension.kind == ComprehensionKind::Generator {
      // A generator expression runs as it is consumed, if it is: what it does, and what it
      // requires of the parameters it uses, may not happen. Only its first iterable is
      // evaluated, and asked for an iterator, where the expression is written.
      if let Some(first) = comprehension.clauses.first() {
        self.quiet += 1;
        self.infer_expr(first.iter);
        self.quiet -= 1;
        // What its elements must provide is only what the expression uses if it runs.
        if let Expr::Name(name) = &self.module.exprs[first.iter] {
          self.scope.constrain_param_elements(name, &Ty::Unknown);
        }
      }
      let before = self.scope.clone();
      self.infer_clauses(comprehension, 0, &mut produced);
      self.scope.merge(before);
    } else {
      self.infer_clauses(comprehension, 0, &mut produced);
    }
    self.scope.restore_locals(hidden);

    let (mut element, mut value) = produced;
    self.scope.heap.compact(&mut element);
    self.scope.heap.compact(&mut value);
    match comprehension.kind {
      ComprehensionKind::List => self.alloc(Ty::List(Box::new(element))),
      ComprehensionKind::Set => self.alloc(Ty::Set(Box::new(element))),
      ComprehensionKind::Dict => self.alloc(Ty::Dict {
        key: Box::new(element),
        value: Box::new(value),
      }),
      // TODO: a generator expression runs as it is consumed, not where it is written.
      ComprehensionKind::Generator => Ty::Iterable(Box::new(element)),
    }
  }

  /// Infers the clauses of `comprehension` from `index` inwards, joining what each iteration
  /// produces into `produced` (the element, and the value for a dict).
  fn infer_clauses(
    &mut self,
    comprehension: &'m Comprehension,
    index: usize,
    produced: &mut (Ty, Ty),
  ) {
    let Some(clause) = comprehension.clauses.get(index) else {
      let element = self.infer_expr(comprehension.element);
      produced.0 = Ty::union([std::mem::replace(&mut produced.0, Ty::Never), element]);
      if let Some(value) = comprehension.value {
        let value = self.infer_expr(value);
        produced.1 = Ty::union([std::mem::replace(&mut produced.1, Ty::Never), value]);
      }
      return;
    };
    self.infer_for_with(&clause.target, clause.iter, &mut |this| {
      // An iteration produces an element only if every condition holds. `skipped` is the
      // state on the path where one does not: taken once the first condition that could fail
      // has been evaluated, since evaluating it happens either way.
      let mut skipped = None;
      let mut excluded = false;
      for condition in &clause.conditions {
        let condition_ty = this.infer_expr(*condition);
        match this.truthiness_of(&condition_ty) {
          Some(true) => {}
          Some(false) => {
            excluded = true;
            break;
          }
          None => {
            skipped.get_or_insert_with(|| this.scope.clone());
            this.narrow(*condition, true);
          }
        }
      }
      if !excluded {
        this.infer_clauses(comprehension, index + 1, produced);
      }
      if let Some(skipped) = skipped {
        this.scope.merge(skipped);
      }
      Flow::Next
    });
  }

  /// A `for` loop over `iter`, binding `target`, whose body is inferred by `body`.
  fn infer_for_with(
    &mut self,
    target: &'m AssignTarget,
    iter: ExprId,
    body: &mut dyn FnMut(&mut Self) -> Flow,
  ) {
    let module = self.module;
    let iter_ty = self.infer_expr(iter);
    if self.is_iterable(&iter_ty) == Some(false) {
      self.error(
        "type::not-iterable",
        format!("`{}` is not iterable", self.show(&iter_ty)),
        module.span(iter),
      );
    }
    // Looping over an instance calls its `__iter__`, or `__getitem__` with successive indexes.
    let through_method = match self.call_dunder(&iter_ty, "__iter__", Vec::new()) {
      // What it gives is asked for its next item each time round.
      Some(iterator) => Some(
        self
          .call_dunder(&iterator, "__next__", Vec::new())
          .unwrap_or_else(|| self.elements_of(&iterator)),
      ),
      None => self.call_dunder(&iter_ty, "__getitem__", vec![Ty::Int(None)]),
    };
    let element = through_method.unwrap_or_else(|| self.elements_of(&iter_ty));
    // Nothing to loop over: the body does not run.
    let empty = match &self.load(&iter_ty) {
      Ty::Tuple(items) => items.is_empty(),
      Ty::List(elements) | Ty::Set(elements) => **elements == Ty::Never,
      Ty::Dict { key, .. } => **key == Ty::Never,
      _ => false,
    };
    if empty {
      return;
    }
    // The collection being looped over, if the body can change it under the name it has here.
    let looped = match &module.exprs[iter] {
      Expr::Name(name) => iter_ty.object_ref().map(|object| (name, object)),
      _ => None,
    };

    // Looping over a parameter: the loop variable stands for its elements, and how the body
    // uses it is what the elements must provide.
    let parameter = match &module.exprs[iter] {
      Expr::Name(name) if self.scope.is_open_param(name) => Some(name),
      _ => None,
    };
    let loop_variable = match (parameter, target) {
      (Some(parameter), AssignTarget::Name(variable)) => {
        // Required even if the loop runs zero times: recorded before the body is looked at.
        self.scope.constrain_param_elements(parameter, &Ty::Never);
        Some((parameter, variable))
      }
      (Some(parameter), _) => {
        // Unpacked elements are not followed further.
        self.scope.constrain_param_elements(parameter, &Ty::Unknown);
        None
      }
      (None, _) => None,
    };

    self.infer_loop(
      |this| {
        let followed = loop_variable
          .is_some_and(|(parameter, variable)| this.scope.open_element(parameter, variable));
        if !followed {
          // What it holds now, which the body may have added to since the loop started.
          let current = looped.and_then(|(name, object)| {
            let now = this.scope.lookup(name)?;
            (now.object_ref() == Some(object)).then(|| this.elements_of(now))
          });
          this.assign(target, current.unwrap_or_else(|| element.clone()));
        }
        body(this)
      },
      |scope| {
        if let Some((_, variable)) = loop_variable {
          scope.close_element(variable);
        }
      },
    );
  }

  /// Infers a loop body that runs any number of times, leaving `self.scope` as the state after
  /// the loop. `finish` is applied to each state that reaches the end of an iteration.
  ///
  /// TODO: evaluate loops whose bounds are known, as calls are (opt-in, with a step budget).
  fn infer_loop(
    &mut self,
    mut iteration: impl FnMut(&mut Self) -> Flow,
    finish: impl Fn(&mut Scope),
  ) {
    // Find a state that covers every iteration: starting from the state before the loop, keep
    // joining in what one more iteration produces until nothing changes (`i = 0` before a loop
    // that does `i = i + 1` settles on `int`). These passes are silent; the state they start
    // from is not yet the one the body really runs in.
    // Nothing is reported or recorded while a call is evaluated or during another loop's
    // silent passes, so there the covering state is all that is needed.
    let unobserved = self.quiet > 0 || self.call_depth > 0;
    // A loop may not run at all.
    self.conditional += 1;
    let mut entry = self.scope.clone();
    let mut stable = false;
    self.quiet += 1;
    for _ in 0..MAX_LOOP_PASSES {
      self.scope = entry.clone();
      let mut next = entry.clone();
      if let Some(after) = self.infer_iteration(&mut iteration, &finish) {
        next.merge(after);
      }
      if next == entry {
        stable = true;
        break;
      }
      entry = next;
    }
    if !stable {
      // Still changing after that many passes. What the loop would go on to change is not
      // only what changed in the last pass (a value handed along a chain of variables reaches
      // one more each pass), so nothing the program holds is taken as known.
      entry.forget_all_data();
    }
    self.quiet -= 1;
    if unobserved {
      // It already includes what an iteration from it produces.
      self.scope = entry;
      self.conditional -= 1;
      return;
    }

    // The reported pass, from the covering state.
    self.scope = entry.clone();
    let after = self.infer_iteration(&mut iteration, &finish);
    self.scope = entry;
    if let Some(after) = after {
      self.scope.merge(after);
    }
    self.conditional -= 1;
  }

  /// Infers the loop body once from `self.scope`. Returns the joined state of every path that
  /// reaches the end of the iteration (including through `break` / `continue`), if any does.
  fn infer_iteration(
    &mut self,
    iteration: &mut impl FnMut(&mut Self) -> Flow,
    finish: &impl Fn(&mut Scope),
  ) -> Option<Scope> {
    self.loop_exits.push(Vec::new());
    let flow = iteration(self);
    let exits = self.loop_exits.pop().unwrap();

    let mut states = exits.into_iter();
    let mut end = match flow {
      Flow::Next => self.scope.clone(),
      Flow::Exit => states.next()?,
    };
    finish(&mut end);
    for mut state in states {
      finish(&mut state);
      end.merge(state);
    }
    Some(end)
  }

  /// Updates the current path with what follows from `test` being truthy (or falsy).
  pub(super) fn narrow(&mut self, test: ExprId, truth: bool) {
    let module = self.module;
    match &module.exprs[test] {
      Expr::Unary {
        op: UnaryOp::Not,
        operand,
      } => self.narrow(*operand, !truth),

      // `a and b` being true means both are; `a or b` being false means neither is.
      Expr::BoolOp { op, lhs, rhs } if (*op == BoolOp::And) == truth => {
        self.narrow(*lhs, truth);
        self.narrow(*rhs, truth);
      }

      // A truthy value is not `None`.
      Expr::Name(name) if truth => self.narrow_none(name, false),

      // A falsy list, set or dict is empty.
      Expr::Name(name) => {
        // The object is, whatever it is called; one that stands for several is not known to be.
        if let Some(Ty::Ref(object)) = self.scope.lookup(name).cloned()
          && !self.scope.heap.is_summary(object)
        {
          let emptied = self.scope.heap.contents(object).emptied();
          self.scope.heap.store(object, emptied);
        }
      }

      Expr::Compare { op, lhs, rhs } => {
        let (Expr::Name(name), Expr::None) = (&module.exprs[*lhs], &module.exprs[*rhs]) else {
          return;
        };
        match op {
          CompareOp::Is | CompareOp::Eq => self.narrow_none(name, truth),
          CompareOp::IsNot | CompareOp::NotEq => self.narrow_none(name, !truth),
          _ => {}
        }
      }

      Expr::Call { callee, args, .. } => {
        let Expr::Name(function) = &module.exprs[*callee] else {
          return;
        };
        if self.scope.lookup(function).is_some() {
          // Shadowed: not the builtin.
          return;
        }
        match (function.as_str(), &args[..]) {
          // `callable(x)` is a check for one particular attribute.
          ("callable", [object]) => {
            if let Expr::Name(name) = &module.exprs[*object] {
              self.narrow_hasattr(name, crate::ty::CALL, truth);
            }
          }
          ("hasattr", [object, attr]) => {
            if let (Expr::Name(name), Expr::Str(attr)) =
              (&module.exprs[*object], &module.exprs[*attr])
            {
              self.narrow_hasattr(name, attr, truth);
            }
          }
          ("isinstance", [object, class]) => {
            if let Expr::Name(name) = &module.exprs[*object] {
              let class = match &module.exprs[*class] {
                Expr::Name(class) => self.scope.lookup(class).cloned(),
                _ => None,
              };
              self.narrow_isinstance(name, class, truth);
            }
          }
          _ => {}
        }
      }

      _ => {}
    }
  }

  pub(super) fn narrow_none(&mut self, name: &str, is_none: bool) {
    let Some(ty) = self.scope.lookup(name) else {
      return;
    };
    let narrowed = match ty {
      // An unconstrained parameter narrowed to `None` records that this path accepts `None`.
      Ty::Unknown if is_none => Ty::None,
      Ty::Union(members) if is_none && members.contains(&Ty::None) => Ty::None,
      Ty::Union(members) if !is_none => {
        Ty::union(members.iter().filter(|m| **m != Ty::None).cloned())
      }
      // Anything else is already as narrow as the test can make it, or contradicts the test
      // (the path is unreachable).
      _ => return,
    };
    self.scope.narrow(name, narrowed);
  }

  fn narrow_hasattr(&mut self, name: &str, attr: &str, truth: bool) {
    if self.scope.is_open_param(name) {
      if truth {
        self.scope.guard(name, Some(attr));
      }
      return;
    }
    self.narrow_members(name, |this, member| {
      this.has_attribute(member, attr) != Some(!truth)
    });
  }

  fn narrow_isinstance(&mut self, name: &str, class: Option<Ty>, truth: bool) {
    if self.scope.is_open_param(name) {
      if truth {
        // The path has established the parameter's type nominally; what it reads from it is
        // not a structural requirement on callers.
        self.scope.guard(name, None);
      }
      return;
    }
    let Some(Ty::Class { id, .. }) = class else {
      return;
    };
    self.narrow_members(name, |this, member| match this.class_of(member) {
      Some(class) => match this.is_subclass(class, id) {
        Some(is_instance) => is_instance == truth,
        // It may or may not inherit from the tested class.
        None => true,
      },
      _ => true,
    });
  }

  /// Keeps the members of union-typed `name` that `keep` allows on this path.
  fn narrow_members(&mut self, name: &str, keep: impl Fn(&Self, &Ty) -> bool) {
    let Some(Ty::Union(members)) = self.scope.lookup(name) else {
      return;
    };
    let kept: Vec<Ty> = members
      .iter()
      .filter(|member| keep(self, member))
      .cloned()
      .collect();
    if !kept.is_empty() {
      self.scope.narrow(name, Ty::union(kept));
    }
  }
}
