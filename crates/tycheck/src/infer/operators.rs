//! Operators as they are written: arithmetic, comparisons, `in`, `and`, `or`, `not` and the
//! conditional expression (6.6 to 6.13). What each gives for values of known types is in `ops.rs`.

use super::*;

impl<'m> TyCheck<'m> {
  /// `lhs op rhs`, for the arithmetic and bitwise operators (6.7 to 6.9).
  pub(super) fn infer_binary_operation(
    &mut self,
    id: ExprId,
    op: BinaryOp,
    lhs_expr: ExprId,
    rhs_expr: ExprId,
  ) -> Ty {
    let module = self.module;
    let lhs = self.infer_expr(lhs_expr);
    let rhs = self.infer_expr(rhs_expr);
    let (method, reflected) = ops::binary_methods(op);
    if self.usage.augmented != Some(self.here(id)) && answers_for_its_own_kind(&rhs) {
      self.require_dunder(lhs_expr, method);
    }
    if matches!(lhs, Ty::Int(_) | Ty::Float(_) | Ty::Bool(_)) {
      self.require_dunder(rhs_expr, reflected);
    }
    match self.binary_dunder(op, &lhs, &rhs) {
      Some(result) => result,
      None => {
        let literal = matches!(module.exprs[rhs_expr], Expr::Int(_) | Expr::Float(_));
        let divide = |this: &mut Self| this.infer_binary(op, &lhs, &rhs, module.span(id));
        self.with(|this| &mut this.usage.literal_divisor, literal, divide).0
      }
    }
  }

  /// `-x`, `+x`, `~x` and `not x` (6.6, 6.11).
  pub(super) fn infer_unary_operation(
    &mut self,
    id: ExprId,
    op: UnaryOp,
    operand_expr: ExprId,
  ) -> Ty {
    let module = self.module;
    // `not x` only asks whether `x` is true: an `obj.__dict__` there is only read.
    let operand = match op {
      UnaryOp::Not => self.read_only(operand_expr),
      _ => self.infer_expr(operand_expr),
    };
    let dunder = match op {
      UnaryOp::Not => None,
      UnaryOp::Neg => Some("__neg__"),
      UnaryOp::Pos => Some("__pos__"),
      UnaryOp::Invert => Some("__invert__"),
    };
    if let Some(dunder) = dunder {
      self.require_dunder(operand_expr, dunder);
    }
    match (op, dunder) {
      (UnaryOp::Not, _) => Ty::Bool(self.truthiness_of(&operand).map(|truth| !truth)),
      (_, Some(dunder)) => match self.call_dunder(&operand, dunder, Vec::new()) {
        Some(result) => result,
        None if ops::refuses_unary(op, &self.load(&operand)) => {
          let symbol = match op {
            UnaryOp::Neg => "-",
            UnaryOp::Pos => "+",
            _ => "~",
          };
          let message = format!(
            "bad operand type for unary `{symbol}`: `{}`",
            self.show(&operand)
          );
          self.error(Rule::UnsupportedOperand, message, module.span(id));
          Ty::Error
        }
        None => ops::infer_unary(op, &self.load(&operand)),
      },
      (_, None) => Ty::External,
    }
  }

  /// `lhs op rhs`, for the comparisons other than `in` (6.10).
  pub(super) fn infer_comparison(
    &mut self,
    op: CompareOp,
    lhs_expr: ExprId,
    rhs_expr: ExprId,
  ) -> Ty {
    let lhs = self.infer_expr(lhs_expr);
    let rhs = self.infer_expr(rhs_expr);
    // What a test on this path found not to be `None` still is not.
    if matches!(op, CompareOp::Is | CompareOp::IsNot)
      && rhs == Ty::None
      && lhs == Ty::External
      && let Expr::Name(name) = &self.module.exprs[lhs_expr]
      && self.scope.is_not_none(name)
    {
      return Ty::Bool(Some(op == CompareOp::IsNot));
    }
    // Comparing containers compares what they hold.
    if !matches!(op, CompareOp::Is | CompareOp::IsNot) {
      self.contents_used_through(&lhs, COMPARING);
      self.contents_used_through(&rhs, COMPARING);
    }
    if let Some((method, reflected)) = ops::ordering_methods(op) {
      if answers_for_its_own_kind(&rhs) {
        self.require_dunder(lhs_expr, method);
      }
      if answers_for_its_own_kind(&lhs) {
        self.require_dunder(rhs_expr, reflected);
      }
    }
    let by_equality = matches!(op, CompareOp::Eq | CompareOp::NotEq);
    // Neither side defines how it compares (6.10.1): objects and classes are equal only to
    // themselves, builtin values by value, as a membership test finds them.
    if by_equality
      && self.compares_by_default(&lhs)
      && self.compares_by_default(&rhs)
      && let Some(equal) = self.matches_member(&lhs, &rhs)
    {
      return Ty::Bool(Some(equal != (op == CompareOp::NotEq)));
    }
    if let Some(result) = self.compare_dunder(op, &lhs, &rhs) {
      // What a comparison method returns need not be a `bool`: peewee's columns give an
      // expression to put in a query.
      result
    } else if by_equality && (self.eq_is_hooked(&lhs) || self.eq_is_hooked(&rhs)) {
      // An `__eq__` that is not followed may give anything.
      Ty::External
    } else if !matches!(op, CompareOp::Is | CompareOp::IsNot)
      && (may_compare_as_it_likes(&self.load(&lhs))
        || may_compare_as_it_likes(&self.load(&rhs)))
    {
      // Something not known may have a comparison method that gives anything.
      Ty::External
    } else {
      // Not decided by what a value is only declared to be; see `truthiness_of`.
      let declared = self.scope.heap.is_declared(&lhs) || self.scope.heap.is_declared(&rhs);
      // Identity (6.10.3): whether they are the same object.
      if matches!(op, CompareOp::Is | CompareOp::IsNot)
        && !declared
        && let Some(same) = self.identical(&lhs, &rhs)
      {
        return Ty::Bool(Some(same != (op == CompareOp::IsNot)));
      }
      if let Some(answer) = self.sets_compared(op, &lhs, &rhs) {
        return Ty::Bool(Some(answer));
      }
      let compared = ops::infer_compare(op, &lhs, &rhs);
      if declared { Ty::Bool(None) } else { compared }
    }
  }

  /// Whether `lhs < rhs` (6.10.1), where that is known: from their values, or what the `__lt__` of one
  /// (or `__gt__` of the other) gives.
  pub(super) fn is_less(&mut self, lhs: &Ty, rhs: &Ty) -> Option<bool> {
    if let Some(answer) = self.compare_dunder(CompareOp::Lt, lhs, rhs) {
      return self.truthiness_of(&answer);
    }
    if self.scope.heap.is_declared(lhs) || self.scope.heap.is_declared(rhs) {
      return None;
    }
    ops::ordering(lhs, rhs).map(std::cmp::Ordering::is_lt)
  }

  /// `element in container`, and `not in` (6.10.2).
  pub(super) fn infer_membership(
    &mut self,
    negated: bool,
    element_expr: ExprId,
    container_expr: ExprId,
  ) -> Ty {
    let module = self.module;
    let element = self.infer_expr(element_expr);
    // Asked whether it holds the element, the container is only read (6.10.2): an
    // `obj.__dict__` there is what the object holds, not handed anywhere.
    let container = self.read_only(container_expr);
    if self.supports_membership(&container) == Some(false) {
      self.error(
        Rule::UnsupportedOperand,
        format!(
          "`in` cannot look through `{}`: it is not a container",
          self.show(&container)
        ),
        module.span(container_expr),
      );
      return Ty::Error;
    }
    // An iterator is gone through to find it (6.10.2): up to it, and to the end where it is
    // not there.
    if let Expr::Name(name) = &module.exprs[container_expr] {
      self.pass_unless_decided(name, container_expr);
    }
    // Only a string can be looked for in a string.
    if matches!(container, Ty::Str(_) | Ty::StrAround(_))
      && matches!(element, Ty::Int(_) | Ty::Float(_) | Ty::Bool(_) | Ty::None)
    {
      self.error(
        Rule::UnsupportedOperand,
        format!(
          "`in` a string looks for a string, not `{}`",
          self.show(&element)
        ),
        module.span(element_expr),
      );
      return Ty::Error;
    }
    self.require_dunder(container_expr, call::CONTAINS);
    // A string in a string, both known.
    if let (Ty::Str(Some(part)), Ty::Str(Some(whole))) = (&element, &container) {
      return Ty::Bool(Some(whole.contains(part.as_str()) != negated));
    }
    // An object that is a dict: looked for in the dict it holds.
    let container = self.held_dict_for(&container, call::CONTAINS).unwrap_or(container);
    // A class's own `__contains__` is asked; otherwise each element is compared with
    // what is looked for.
    match self.call_dunder(&container, call::CONTAINS, vec![element.clone()]) {
      // The truth of what it gives.
      Some(answered) => Ty::Bool(self.truthiness_of(&answered).map(|found| found != negated)),
      None => {
        // A dict, or its keys, compares what is looked for with its keys only.
        let keys = match &container {
          Ty::View(dict, ty::ViewOf::Keys) => self.load(dict),
          other => self.load(other),
        };
        // Each is compared for equality with what is looked for, which a dict or set hashes
        // first: their `__eq__` (and `__hash__`), not every method of everything they hold.
        if container.instance_class().is_some() {
          self.used_unseen(&container);
          self.used_through(&element, COMPARING);
        } else if let Ty::Dict { key, .. } = &keys {
          self.compared_through(key, EQUALITY);
          self.compared_through(&element, HASHING);
        } else if let Ty::Set(_, members, _) = &keys {
          self.compared_through(members, EQUALITY);
          self.compared_through(&element, HASHING);
        } else {
          self.compared_through(&keys.iter_element(), EQUALITY);
          self.compared_through(&element, EQUALITY);
        }
        // A key looked for in a dict followed key by key, or in its keys.
        let dict = match &container {
          Ty::View(dict, ty::ViewOf::Keys) => self.load(dict),
          other => self.load(other),
        };
        let key_of = |key: &Ty| self.dict_key(key);
        let found = match self.members_of(&container) {
          Some(members) => collections::look_up(&members, &element, &key_of),
          None => collections::find(&dict, &element, &key_of),
        };
        // A string that is none of those a set of strings may hold.
        let absent_from_set = match (&dict, &element) {
          (Ty::Set(_, members, _), Ty::Str(Some(wanted))) => members
            .key_strings()
            .is_some_and(|names| !names.iter().any(|name| *name == *wanted)),
          _ => false,
        };
        match found {
          Some(collections::Found::Present(_)) => Ty::Bool(Some(!negated)),
          Some(collections::Found::Absent) => Ty::Bool(Some(negated)),
          _ if absent_from_set => Ty::Bool(Some(negated)),
          // A module's names (`name in globals()`): what it has bound so far.
          _ if let (Ty::Namespace(module), Ty::Str(Some(wanted))) = (&dict, &element)
            && let Some(id) = self.index.module(module)
            && let Some(bound) = self.scope.module_binds(id, wanted) =>
          {
            Ty::Bool(Some(bound != negated))
          }
          // Each item compared with what is looked for, where they are known (6.10.2);
          // without a `__contains__`, what going through the object gives.
          _ => {
            let known = match container.instance_class() {
              Some(_) => self
                .elements_through_methods(&container)
                .and_then(|elements| self.absent_from(&elements, &element)),
              None => self.contains_known(&container, &element),
            };
            Ty::Bool(known.map(|found| found != negated))
          }
        }
      }
    }
  }

  /// `lhs and rhs`, `lhs or rhs` (6.11).
  pub(super) fn infer_bool_op(&mut self, id: ExprId, op: BoolOp, lhs: ExprId, rhs: ExprId) -> Ty {
    // `and` evaluates its right side only when the left is truthy; `or` when it is falsy.
    let rhs_when = op == BoolOp::And;
    let lhs_ty = self.infer_expr(lhs);
    let truth = self.truth_of(lhs, &lhs_ty);
    self.names.note_test(self.current, self.module.span(lhs), truth);
    match truth {
      Some(truth) if truth == rhs_when => self.infer_expr(rhs),
      Some(_) => lhs_ty,
      // A collection that is falsy is empty.
      None if rhs_when => {
        let mut rhs_truth = None;
        let ty = self.infer_either(
          lhs,
          |this| {
            let ty = this.infer_expr(rhs);
            rhs_truth = this.truth_of(rhs, &ty);
            ty
          },
          // It is the same object, but one that is empty here and may not be elsewhere:
          // it is stood in for by an empty one that may be any of its kind.
          |this| match this.load(&lhs_ty) {
            held if lhs_ty.is_collection() => this.scope.heap.alloc_summary(held.emptied()),
            _ => this.falsy_part(&lhs_ty),
          },
        );
        // Falsy either way: the left side was, or the right side is.
        if rhs_truth == Some(false) {
          self.decided_truth = Some((self.here(id), false));
        }
        ty
      }
      None => {
        let mut rhs_truth = None;
        let ty = self.infer_either(
          lhs,
          // Only what may be truthy is given: a `None` on the left is passed over.
          |_| lhs_ty.part_that_may_be(true),
          |this| {
            let ty = this.infer_expr(rhs);
            rhs_truth = this.truth_of(rhs, &ty);
            ty
          },
        );
        if rhs_truth == Some(true) {
          self.decided_truth = Some((self.here(id), true));
        }
        ty
      }
    }
  }

  /// `body if test else orelse` (6.13).
  pub(super) fn infer_conditional(&mut self, test: ExprId, body: ExprId, orelse: ExprId) -> Ty {
    // What the test was worked out from is relied on only if it picks the branch: where it
    // does not, both are taken, and the value is whichever each gives.
    let (test_ty, test_relied) = self.relying_apart(|this| this.read_only(test));
    let truth = self.truth_of(test, &test_ty);
    self.names.note_test(self.current, self.module.span(test), truth);
    if truth.is_some() && test_relied {
      self.relied.on_declared.set(true);
    }
    match truth {
      Some(true) => self.infer_expr(body),
      Some(false) => self.infer_expr(orelse),
      None => self.infer_either(
        test,
        |this| this.infer_expr(body),
        |this| this.infer_expr(orelse),
      ),
    }
  }
}
