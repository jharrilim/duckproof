//! Control flow: each branch is inferred on its own copy of the path state, and the copies are
//! joined where the paths meet. Conditions narrow what a path knows.

use crate::ty::SetKind;
use diagnostics::Rule;
use hir::{
  AssignTarget, BoolOp, CompareOp, Comprehension, ComprehensionKind, ExceptHandler, Expr, ExprId,
  Stmt, UnaryOp, WithItem,
};

use super::state::LoopKey;
use super::uses::Need;
use super::{CatchFrame, Catches, Flow, Pending, TyCheck};
use crate::scope::{Cause, Scope, TestedClass};
use crate::ty::{IterOf, Ty, ViewOf};

/// Most items a loop is followed through one by one.
const MAX_EACH: usize = 64;

/// What a loop followed item by item goes through.
enum Each {
  /// These items, each with whether it is certainly there.
  Items(Vec<(Ty, bool)>),
  /// The items of this list, as they are when each is reached.
  List(Ty),
}

/// Bound on the passes spent looking for a loop's covering state before giving up on precision.
const MAX_LOOP_PASSES: usize = 8;

impl<'m> TyCheck<'m> {
  pub(super) fn infer_if(&mut self, test: ExprId, body: &'m [Stmt], orelse: &'m [Stmt]) -> Flow {
    // A condition whose value is known selects its branch; the other is dead on this path.
    self.forgotten_truth = None;
    // A test only asks whether its value is true: an `obj.__dict__` tested is only read.
    let test_ty = self.read_only(test);
    // A test of what an object gets from its class, in a definition: the branch the value
    // there now rules out runs only if something changes the class first.
    let held_now = match self.forgotten_truth.take() {
      Some((expr, truth)) if expr == self.here(test) => Some(truth),
      _ => None,
    };
    // A test of the version of Python: the checker is checking for Python 3.
    let span = self.module.span(test);
    let version = if self.module.names.true_on_py3.contains(&span) {
      Some(true)
    } else if self.module.names.false_on_py3.contains(&span) {
      Some(false)
    } else {
      None
    };
    // `TYPE_CHECKING` imported from `typing` is false whenever the program runs (Library
    // Reference, `typing.TYPE_CHECKING`), however late a function that tests it is called.
    let truth = version
      .or_else(|| self.names_type_checking(test).then_some(false))
      .or_else(|| self.truth_of(test, &test_ty));
    // `if TYPE_CHECKING:` is not run, but what it holds is said to type checkers (Library
    // Reference, `typing.TYPE_CHECKING`): an annotation there declares what an attribute holds
    // (`fp: io.BufferedIOBase` in a class body), as one that is run does. An `assert` declares
    // what holds; it is taken so where what it narrows is itself declared, so that only
    // warnings rest on it: nothing checks it when the program runs.
    if truth == Some(false)
      && match &self.module.exprs[test] {
        Expr::Name(name) => name == "TYPE_CHECKING",
        Expr::Attribute { attr, .. } => attr == "TYPE_CHECKING",
        _ => false,
      }
    {
      for stmt in body {
        if let Stmt::Declare { target, annotation } = stmt {
          self.declare_attribute(target, annotation);
        }
        if let Stmt::FunctionDef(def) = stmt
          && def.name == "__get__"
          && self.scope.in_class_body()
          && let Some(class) = self.class_stack.last()
        {
          self.classes[*class].says_get = true;
        }
        if let Stmt::If {
          test: asserted,
          body: passed,
          orelse: raised,
        } = stmt
          && matches!(passed.as_slice(), [Stmt::Pass])
          && matches!(raised.as_slice(), [Stmt::Raise { .. }])
          && (self.declared.now
            || self.subject_of(*asserted).is_some_and(|subject| {
              matches!(&self.module.exprs[subject], Expr::Name(name)
                if self.scope.lookup(name).is_some_and(wholly_declared))
            }))
        {
          self.narrow(*asserted, true);
        }
      }
    }
    self.names.note_test(self.current, span, truth);
    let decided = match truth {
      Some(true) => Some(body),
      Some(false) => Some(orelse),
      None => None,
    };
    if let Some(taken) = decided {
      let flow = self.infer_block(taken);
      // A branch that ends in a call that is not followed (`else: parser.error(...)`)
      // may end there: the call may never return.
      if flow == Flow::Next && self.last_call.unfollowed && matches!(taken.last(), Some(Stmt::Expr(_))) {
        self.scope.note_unfollowed_end();
      }
      return flow;
    }

    // Which branch runs is not known: neither is reached for certain.
    self.either(
      |this| {
        this.narrow(test, true);
        this.speculating(held_now == Some(false), |this| this.infer_block(body))
      },
      |this| {
        this.narrow(test, false);
        this.speculating(held_now == Some(true), |this| this.infer_block(orelse))
      },
    )
  }

  /// Follows two ways on from here, only one of which is taken, and joins what they leave.
  fn either(&mut self, one: impl FnOnce(&mut Self) -> Flow, other: impl FnOnce(&mut Self) -> Flow) -> Flow {
    let (then_flow, then_scope, else_flow) = self.in_condition(|this| {
      let before = this.scope.clone();
      let then_flow = one(this);
      let then_scope = std::mem::replace(&mut this.scope, before);
      (then_flow, then_scope, other(this))
    });

    match (then_flow, else_flow) {
      (Flow::Exit, Flow::Exit) => Flow::Exit,
      // Only the `else` path continues, and `self.scope` already is its state.
      (Flow::Exit, Flow::Next) => {
        self.scope.leave_conditions(self.depth());
        Flow::Next
      }
      (Flow::Next, Flow::Exit) => {
        self.scope = then_scope;
        self.scope.leave_conditions(self.depth());
        Flow::Next
      }
      (Flow::Next, Flow::Next) => {
        let else_scope = std::mem::replace(&mut self.scope, then_scope);
        self
          .scope
          .merge_as(else_scope, Cause::Ordinary(self.depth()));
        self.scope.leave_conditions(self.depth());
        Flow::Next
      }
    }
  }

  /// Statements at the start of `stmts` that go one way or the other by whether one variable is
  /// `None`, each an `if` that asks it again with nothing that matters between them: the variable
  /// holds one object all along, so what one test found the next finds (6.10.3). Followed once with
  /// `None` in it and once without, what a branch left is there for the later tests that go with it,
  /// and not for the others. How many, and how they end; `None` where there are no such statements.
  /// Only in a call that is followed, where what the variable holds came with the call.
  pub(super) fn infer_asking_again(&mut self, stmts: &'m [Stmt]) -> Option<(usize, Flow)> {
    let [Stmt::If { test, .. }, _, ..] = stmts else {
      return None;
    };
    if self.following.depth == 0 {
      return None;
    }
    let module = self.module;
    let mut names = Vec::new();
    asked_none(module, *test, &mut names);
    let (name, count) = names.into_iter().find_map(|name| {
      let held = self.scope.certainly_bound(name)?;
      let undecided = match held {
        Ty::External => !self.scope.is_not_none(name),
        Ty::Union(members) => members.contains(&Ty::None),
        _ => false,
      };
      if !undecided || self.scope.is_open_param(name) || self.scope.is_volatile_here(name) {
        return None;
      }
      let mut last = 0;
      for (at, stmt) in stmts.iter().enumerate() {
        match stmt {
          Stmt::If { test, body, orelse } => {
            let mut asked = Vec::new();
            asked_none(module, *test, &mut asked);
            if !asked.contains(&name) {
              break;
            }
            last = at;
            if binds(body, name) || binds(orelse, name) {
              break;
            }
          }
          Stmt::Pass => {}
          Stmt::Assign {
            target: AssignTarget::Name(target),
            value,
            ..
          } if target != name
            && matches!(
              module.exprs[*value],
              Expr::None | Expr::Bool(_) | Expr::Int(_) | Expr::Float(_) | Expr::Str(_)
            ) => {}
          _ => break,
        }
      }
      (last > 0).then_some((name, last + 1))
    })?;
    let stmts = &stmts[..count];
    let flow = self.either(
      |this| {
        this.narrow_none(name, true);
        this.infer_statements(stmts)
      },
      |this| {
        this.narrow_none(name, false);
        this.infer_statements(stmts)
      },
    );
    Some((count, flow))
  }

  /// Runs `work` on some paths only: what it does may have been done, or not, as for a branch
  /// of an `if` whose test is not known.
  pub(super) fn on_some_paths(&mut self, work: impl FnOnce(&mut Self)) {
    let before = self.scope.clone();
    self.in_condition(work);
    self.scope.merge_as(before, Cause::Ordinary(self.depth()));
    self.scope.leave_conditions(self.depth());
  }

  /// Runs `work`, on a path only a change to a class can open if `speculative`.
  fn speculating<T>(&mut self, speculative: bool, work: impl FnOnce(&mut Self) -> T) -> T {
    let depth = self.speculative + u32::from(speculative);
    self.with(|this| &mut this.speculative, depth, work).0
  }

  /// `try`: the body may be left at any point for a handler that catches what was raised.
  pub(super) fn infer_try(
    &mut self,
    body: &'m [Stmt],
    binds: &'m [String],
    handlers: &'m [ExceptHandler],
    orelse: &'m [Stmt],
    finalbody: &'m [Stmt],
  ) -> Flow {
    // A `finally` that ends in `return`, `break` or `continue` swallows what the body
    // raises, as a handler that catches everything would.
    let swallows = matches!(
      finalbody.last(),
      Some(Stmt::Return { .. } | Stmt::Break | Stmt::Continue)
    );
    let mut caught = handlers.iter().fold(Catches::default(), |caught, handler| {
      caught.union(self.catches_of(handler.exception))
    });
    if swallows {
      caught = Catches::ALL;
    }
    let handled = !handlers.is_empty() || swallows;
    // Every handler catches only `ImportError`: one starts only where something in the body
    // may have raised it.
    let import_only = handled && !swallows && handlers.iter().all(|handler| self.catches_only_import(handler.exception));
    let before = self.scope.clone();
    if !finalbody.is_empty() {
      self.ways_out.finally_entries.push((self.ways_out.pending.len(), Vec::new()));
      self.ways_out.pending.push(Pending::Finally(finalbody));
      // It runs wherever the rest of the statement raised, too (8.4).
      self.raising.try_states.push(super::TryStates {
        at: (self.fn_stack.len(), self.following.depth, self.scope.frame_count()),
        states: Some(Vec::new()),
        import_only: false,
      });
      crate::heap::holding();
    }
    if handled {
      crate::heap::holding();
      let classes = match swallows {
        true => None,
        false => handlers
          .iter()
          .map(|handler| self.classes_caught(handler.exception))
          .collect::<Option<Vec<Vec<u32>>>>()
          .map(|classes| classes.concat()),
      };
      self.push_catching(caught, classes);
      self.ways_out.abandoned.push(Vec::new());
      self.raising.try_states.push(super::TryStates {
        at: (self.fn_stack.len(), self.following.depth, self.scope.frame_count()),
        states: Some(Vec::new()),
        import_only,
      });
      if import_only {
        self.raising.watched += 1;
      }
    }
    let (body_flow, succeeds) = self.infer_try_body(body, caught, handled);
    // Where a handler starts from: where any statement of the body began, or ended, or the
    // body was left; or, with too many of those to keep, what is known of the body as a whole.
    let mut entry = None;
    if handled {
      self.raising.catching.pop();
      let left = self.ways_out.abandoned.pop().unwrap_or_default();
      let completed = (body_flow == Flow::Next).then(|| self.scope.clone());
      if import_only {
        self.raising.watched -= 1;
      }
      let recorded = self.raising.try_states.pop().and_then(|recorded| recorded.states);
      let held = match recorded {
        Some(_) => {
          crate::heap::drop_held();
          None
        }
        None => Some(crate::heap::held_since()),
      };
      entry = match recorded {
        // Where something that may have raised `ImportError` began or ended, or the body was
        // left: nowhere, and no handler runs.
        Some(states) if import_only => {
          let mut states = states.into_iter().chain(left);
          states.next().map(|first| {
            let mut entry = first;
            for state in states {
              entry.merge_as(state, Cause::Elsewhere);
            }
            self.bound_part_way(&before, binds, entry)
          })
        }
        recorded => Some(match recorded {
        Some(states) => {
          let mut entry = before.clone();
          for state in states.into_iter().chain(completed).chain(left) {
            entry.merge_as(state, Cause::Elsewhere);
          }
          self.bound_part_way(&before, binds, entry)
        }
        None => {
          let held = held.expect("kept where the states were not");
          self.left_part_way(&before, &held, binds, completed, left)
        }
      }),
      };
      // Nothing in it can raise: no handler runs (8.4.1).
      if succeeds {
        entry = None;
      }
    }

    // The states of the paths that go on past the handlers.
    let mut ends: Vec<Scope> = Vec::new();
    // The `else` runs only where nothing in the body raised, which is not known (8.4.2).
    if body_flow == Flow::Next && self.in_condition_if(entry.is_some(), |this| this.infer_block(orelse)) == Flow::Next {
      ends.push(self.scope.clone());
    }
    if let Some(entry) = &entry {
      // Whether a handler runs, and which, is not known.
      self.in_condition(|this| {
        for (at, handler) in handlers.iter().enumerate() {
          this.scope = entry.clone();
          if let Some(exception) = handler.exception {
            let classes = this.infer_expr(exception);
            // Checking whether what was raised is one of these calls each one's metaclass's
            // `__subclasscheck__`, though what is caught is what inherits from it.
            this.subclass_checks_run(&classes);
            // One before it may have caught whatever was raised: then it is not looked at.
            if !handlers[..at].iter().any(|before| this.catches_of(before.exception) == Catches::ALL) {
              this.catches_no_exception(exception, &classes);
            }
          }
          if let Some(name) = &handler.name {
            this.bind(name, Ty::External);
          }
          let handling = this.raising.handling + 1;
          let (flow, _) = this.with(|this| &mut this.raising.handling, handling, |this| this.infer_block(&handler.body));
          if flow == Flow::Next {
            ends.push(this.scope.clone());
          }
        }
      });
      // Swallowed by the `finally`: on from wherever the body was left.
      if swallows {
        ends.push(entry.clone());
      }
    }
    // The states in which the `finally` was reached by leaving the statement: by `return`,
    // `raise`, `break` or `continue`, in the body, a handler or the `else`.
    let mut left = Vec::new();
    if !finalbody.is_empty() {
      self.ways_out.pending.pop();
      left = self
        .ways_out
        .finally_entries
        .pop()
        .map(|(_, left)| left)
        .unwrap_or_default();
      let raised = match self.raising.try_states.pop().and_then(|recorded| recorded.states) {
        Some(states) => {
          crate::heap::drop_held();
          let mut raised = before.clone();
          for state in states {
            raised.merge_as(state, Cause::Elsewhere);
          }
          self.bound_part_way(&before, binds, raised)
        }
        None => {
          let held = crate::heap::held_since();
          self.left_part_way(&before, &held, binds, None, ends.clone())
        }
      };
      left.push(raised);
    }

    let mut ends = ends.into_iter();
    match ends.next() {
      Some(first) => {
        self.scope = first;
        for end in ends {
          self.scope.merge_as(end, Cause::Ordinary(self.depth()));
        }
        self.scope.leave_conditions(self.depth());
        if left.is_empty() {
          return self.infer_block(finalbody);
        }
        // Checked as it runs on every path to it, those that leave too; what follows is
        // only on the paths that go on.
        let going_on = self.scope.clone();
        for state in left {
          self.scope.merge_as(state, Cause::Elsewhere);
        }
        self.infer_block(finalbody);
        self.scope = going_on;
        self.quietly(|this| this.infer_block(finalbody))
      }
      // No path goes on. The `finally` has run on each way out, without reporting; it is
      // checked here.
      None => {
        if !finalbody.is_empty() {
          let mut left = left.into_iter();
          if let Some(first) = entry.or_else(|| left.next()) {
            self.scope = first;
          }
          for state in left {
            self.scope.merge_as(state, Cause::Elsewhere);
          }
          self.in_condition(|this| this.infer_block(finalbody));
        }
        Flow::Exit
      }
    }
  }

  /// The body of a `try`. It ends where a statement fails in a way a handler catches.
  /// After an import of a module that is not in the project, with a handler for a failed
  /// import, the rest is not known to run: nothing in it is reported.
  ///
  /// Whether each statement of it certainly succeeds, too.
  fn infer_try_body(&mut self, body: &'m [Stmt], caught: Catches, handled: bool) -> (Flow, bool) {
    if !handled {
      return (self.infer_block(body), false);
    }
    let mut succeeds = true;
    let own = self.raising.catching.len() - 1;
    let mut quietened = 0;
    let mut flow = Flow::Next;
    for stmt in body {
      succeeds = succeeds && self.certainly_succeeds(stmt);
      flow = self.infer_stmt(stmt);
      // Raised into one of this statement's handlers: the body ends here.
      if self.raising.caught == Some(own) {
        self.raising.caught = None;
        self.abandon();
        flow = Flow::Exit;
        break;
      }
      // Into a handler further out: it goes on past this one.
      if flow == Flow::Exit || self.raising.caught.is_some() {
        flow = Flow::Exit;
        break;
      }
      if caught.import && quietened == 0 && self.may_fail_to_import(stmt) {
        self.quiet += 1;
        quietened = 1;
      }
    }
    self.quiet -= quietened;
    (flow, succeeds)
  }

  /// Whether running `stmt` from here can raise nothing, for what only reads what is known to be
  /// there.
  fn certainly_succeeds(&self, stmt: &Stmt) -> bool {
    match stmt {
      Stmt::Pass => true,
      Stmt::Return { value: None } => true,
      Stmt::Return { value: Some(value) } | Stmt::Expr(value) => self.certainly_reads(*value).is_some(),
      Stmt::Assign {
        target: AssignTarget::Name(_),
        value,
        ..
      } => self.certainly_reads(*value).is_some(),
      // As many items as there are targets (7.2).
      Stmt::Assign {
        target: AssignTarget::Tuple { names, starred, .. },
        value,
        ..
      } => self
        .certainly_reads(*value)
        .filter(|value| !matches!(value, Ty::Declared(_)))
        .and_then(|value| self.items_given(&value))
        .is_some_and(|(least, most)| match starred {
          Some(_) => least + 1 >= names.len(),
          None => least == names.len() && most == least,
        }),
      _ => false,
    }
  }

  /// What `expr` gives, where working it out from here runs no code of the project's and can raise
  /// nothing: a constant, a variable that is certainly bound, an attribute that an object certainly
  /// holds itself and its class does not answer for (3.3.2.3), an item a dict or list certainly has.
  fn certainly_reads(&self, expr: ExprId) -> Option<Ty> {
    let exact = |held: &Ty| !self.scope.heap.is_declared(held) && !self.stands_for_several(held);
    match &self.module.exprs[expr] {
      Expr::Int(value) => Some(Ty::Int(Some(*value))),
      Expr::Str(text) => Some(Ty::Str(Some(text.as_str().into()))),
      Expr::Bool(value) => Some(Ty::Bool(Some(*value))),
      Expr::None => Some(Ty::None),
      Expr::Name(name) => self.scope.certainly_bound(name).cloned(),
      Expr::Attribute { object, attr } => {
        let object = self.certainly_reads(*object)?;
        self.exact_instance(&object).filter(|_| exact(&object))?;
        let Ty::Instance { class, attrs, .. } = self.load(&object) else {
          return None;
        };
        if !self.reads_plainly(class) || self.bases_hidden(class) {
          return None;
        }
        // Not a data descriptor, which would be asked first.
        let plain = |held: &Ty| {
          matches!(held, Ty::None | Ty::Bool(_) | Ty::Int(_) | Ty::Float(_) | Ty::Str(_) | Ty::Tuple(_) | Ty::Function { .. })
        };
        if self.class_attribute(class, attr).is_some_and(|held| !plain(held)) {
          return None;
        }
        attrs.get(attr).filter(|held| held.without_absent().is_none()).cloned()
      }
      Expr::Subscript { object, index } => {
        let object = self.certainly_reads(*object)?;
        let index = self.certainly_reads(*index)?;
        if !exact(&object) {
          return None;
        }
        let held = self.load(&object);
        if let (Some(items), Ty::Int(Some(at))) = (self.items_of(&object), &index) {
          return Some(items[super::collections::position(items.len(), *at)?].clone());
        }
        // An object as a key runs its `__hash__`, and perhaps an `__eq__`.
        crate::ty::Key::of(&index)?;
        match super::collections::find(&held, &index, &|key: &Ty| self.dict_key(key))? {
          super::collections::Found::Present(value) => Some(value),
          _ => None,
        }
      }
      _ => None,
    }
  }

  /// Whether `stmt` imports a module that is not part of the project.
  fn may_fail_to_import(&self, stmt: &Stmt) -> bool {
    match stmt {
      Stmt::Import(aliases) => aliases
        .iter()
        .any(|alias| !self.index.contains(&alias.name)),
      Stmt::ImportFrom { level, module, .. } => !self
        .index
        .resolve(self.current, *level, module.as_deref())
        .is_some_and(|name| self.index.contains(&name)),
      _ => false,
    }
  }

  /// The state at a point reached from anywhere in a body that began in `before` and made the
  /// stores in `held`: it did nothing, `completed` in one state, was `left` in others, or was left
  /// between any two statements of it or of what it called (see [`Scope::widen_to_held`]).
  /// Nothing is known of the names in `binds`, which the body may have bound.
  fn left_part_way(
    &mut self,
    before: &Scope,
    held: &crate::heap::HeldStores,
    binds: &[String],
    completed: Option<Scope>,
    left: Vec<Scope>,
  ) -> Scope {
    let mut state = before.clone();
    for other in completed.into_iter().chain(left) {
      state.merge_as(other, Cause::Elsewhere);
    }
    let classes = &self.classes;
    state.widen_to_held(before, held, |class, attr| classes[class].attrs.get(attr).cloned());
    let kept = std::mem::replace(&mut self.scope, state);
    for name in binds {
      self.bind(name, Ty::External);
      // Left before the statement that binds it, perhaps: then it is as it was before, which
      // may be unbound, but only on a path that raised.
      let was = before.current_frame();
      if !was.vars.contains_key(name.as_str()) || was.unbound.contains_key(name.as_str()) {
        self.scope.mark_unbound(name, Cause::Elsewhere);
      }
    }
    std::mem::replace(&mut self.scope, kept)
  }

  /// `entry`, where a handler of a `try` starts, for the names in `binds`, which the body may
  /// bind: what the states joined in it hold, or not known where none bound it. One that was
  /// unbound before the body is unbound on the paths that raised before binding it, and only
  /// for that reason.
  fn bound_part_way(&mut self, before: &Scope, binds: &[String], entry: Scope) -> Scope {
    let kept = std::mem::replace(&mut self.scope, entry);
    for name in binds {
      if !self.scope.current_frame().vars.contains_key(name.as_str()) {
        self.bind(name, Ty::External);
      }
      let was = before.current_frame();
      if !was.vars.contains_key(name.as_str()) || was.unbound.contains_key(name.as_str()) {
        self.scope.mark_unbound(name, Cause::Elsewhere);
      }
    }
    std::mem::replace(&mut self.scope, kept)
  }

  /// What `except exception:` catches, of what the checker reports.
  fn catches_of(&self, exception: Option<ExprId>) -> Catches {
    let Some(exception) = exception else {
      return Catches::ALL;
    };
    match &self.module.exprs[exception] {
      Expr::Tuple(items) => items.iter().fold(Catches::default(), |caught, item| {
        caught.union(self.catches_of(Some(*item)))
      }),
      // A builtin exception, unless the module gives the name another meaning.
      Expr::Name(name)
        if self.scope.lookup(name).is_none() && !self.module.bound_names.contains(name) =>
      {
        Catches::of_builtin(name).unwrap_or(Catches::ALL)
      }
      // A class of the project, or something from outside it: it may inherit from any.
      _ => Catches::ALL,
    }
  }

  /// The builtin exception classes `except exception:` names, by their stubs' ids. `None` where it
  /// may catch anything: given no class, or one that is not a builtin one named as such.
  pub(super) fn classes_caught(&self, exception: Option<ExprId>) -> Option<Vec<u32>> {
    match &self.module.exprs[exception?] {
      Expr::Tuple(items) => items
        .iter()
        .map(|item| self.classes_caught(Some(*item)))
        .collect::<Option<Vec<Vec<u32>>>>()
        .map(|classes| classes.concat()),
      Expr::Name(name)
        if self.scope.lookup(name).is_none() && !self.module.bound_names.contains(name) =>
      {
        Some(vec![self.builtin_exception(name)?])
      }
      _ => None,
    }
  }

  /// The stub's id of builtin exception class `name`.
  pub(super) fn builtin_exception(&self, name: &str) -> Option<u32> {
    let class = self.stdlib.class_named("builtins", name)?;
    match self.stdlib.value(class) {
      Ty::Stub(stub) if self.stdlib.class_named("builtins", "BaseException").is_some() => Some(stub.id),
      _ => None,
    }
  }

  /// Whether the handler for `exception` catches only `ImportError` (or `ModuleNotFoundError`,
  /// which is one): the builtin classes, written by their names, alone or in a tuple.
  fn catches_only_import(&self, exception: Option<ExprId>) -> bool {
    let Some(exception) = exception else {
      return false;
    };
    match &self.module.exprs[exception] {
      Expr::Tuple(items) => {
        !items.is_empty() && items.iter().all(|item| self.catches_only_import(Some(*item)))
      }
      Expr::Name(name) => {
        matches!(name.as_str(), "ImportError" | "ModuleNotFoundError")
          && self.scope.lookup(name).is_none()
          && !self.module.bound_names.contains(name)
      }
      _ => false,
    }
  }

  /// Notes that the body goes through parameter `name` here, `to_the_end` or perhaps not
  /// (data model, "Iterator Types"): an iterator given for it has nothing more to give once
  /// gone through to the end, so a function that goes through it again needs something that can
  /// be gone through more than once (see `FunctionInfo::gone_again`).
  ///
  /// A variable holding an iterator, gone through again after a pass to the end on some path to
  /// here, gets nothing: that is reported where it is, `at`.
  pub(super) fn go_through(&mut self, name: &str, at: ExprId, to_the_end: bool) {
    let Some((param, again)) = self.scope.note_gone_through(name, to_the_end) else {
      let holds_iterator = self.scope.lookup(name).is_some_and(super::call::may_be_iterator);
      if holds_iterator && self.scope.note_name_gone_through(name, to_the_end) {
        let message = format!(
          "`{name}` is an iterator, already gone through to the end on some path to here: it gives nothing more"
        );
        self.error(Rule::ExhaustedIterator, message, self.module.span(at));
      }
      return;
    };
    if let Some(ctx) = self.fn_stack.last_mut() {
      if to_the_end {
        ctx.gone_through.insert(param.clone());
      }
      if again {
        ctx.gone_again.insert(param);
      }
    }
  }

  /// `name`, read at `at`, is gone through by a test that stops at an item that decides it
  /// (`x in it`, 6.10.2; `any`, `all`), and goes to the end where none does. A variable holding
  /// an iterator, gone through to the end on some path before, gives nothing; that it is now is
  /// taken back where a test of it finds it decided (see `TyCheck::decided_pass`). A parameter
  /// is gone through, perhaps not to the end.
  pub(super) fn pass_unless_decided(&mut self, name: &str, at: ExprId) {
    if self.scope.is_open_param(name) {
      self.go_through(name, at, false);
      return;
    }
    if !self.scope.lookup(name).is_some_and(super::call::may_be_iterator) {
      return;
    }
    let before = self.scope.name_gone_through(name);
    if self.scope.note_name_gone_through(name, true) {
      let message = format!(
        "`{name}` is an iterator, already gone through to the end on some path to here: it gives nothing more"
      );
      self.error(Rule::ExhaustedIterator, message, self.module.span(at));
    }
    if !before && !self.partial_passes.contains(&(self.current, at)) {
      self.partial_passes.push((self.current, at));
    }
  }

  /// `test` comes out `truth` here: where it is a test that stops at an item that decides it,
  /// and that is how it came out, it did not go through the iterator to the end.
  fn decided_pass(&mut self, test: ExprId, truth: bool) {
    let module = self.module;
    let (read, decided) = match &module.exprs[test] {
      Expr::Membership { negated, container, .. } => (*container, truth != *negated),
      Expr::Call { callee, args, keywords }
        if keywords.is_empty()
          && let [arg] = args.as_slice()
          && let Expr::Name(function) = &module.exprs[*callee]
          && matches!(function.as_str(), "any" | "all")
          && self.scope.lookup(function).is_none() =>
      {
        let read = match &module.exprs[*arg] {
          Expr::Comprehension(comprehension) => match comprehension.clauses.first() {
            Some(first) => first.iter,
            None => return,
          },
          _ => *arg,
        };
        (read, truth == (function == "any"))
      }
      _ => return,
    };
    if decided
      && self.partial_passes.contains(&(self.current, read))
      && let Expr::Name(name) = &module.exprs[read]
    {
      self.scope.forget_name_gone_through(name);
    }
  }

  /// Notes that `name` has been gone through to the end here, as a loop over it finishes.
  fn went_through(&mut self, name: &str) {
    match self.scope.note_gone_through(name, true) {
      Some((param, _)) => {
        if let Some(ctx) = self.fn_stack.last_mut() {
          ctx.gone_through.insert(param);
        }
      }
      None => {
        if self.scope.lookup(name).is_some_and(super::call::may_be_iterator) {
          self.scope.note_name_gone_through(name, true);
        }
      }
    }
  }

  /// Makes a handler that catches `catches` wait for what the body about to be inferred raises.
  fn push_catching(&mut self, catches: Catches, classes: Option<Vec<u32>>) {
    self.raising.catching.push(CatchFrame {
      catches,
      classes,
      conditional: self.conditional,
      fn_depth: self.fn_stack.len(),
      call_depth: self.following.depth,
    });
  }

  /// Records that the body being inferred is left here, for a statement around it that may
  /// go on from this state.
  pub(super) fn abandon(&mut self) {
    if let Some(left) = self.ways_out.abandoned.last_mut() {
      left.push(self.scope.clone());
    }
  }

  /// Runs what the statements around this point run when left, down to the `outside`
  /// outermost ones, innermost first. Nothing is reported: each is checked where it is written.
  pub(super) fn run_pending(&mut self, outside: usize) {
    if self.ways_out.pending.len() <= outside {
      return;
    }
    let pending = self.ways_out.pending.clone();
    self.quietly(|this| {
      for index in (outside..pending.len()).rev() {
        // What runs is outside the statement it belongs to.
        let around = pending[..index].to_vec();
        this.with(|this| &mut this.ways_out.pending, around, |this| this.leave(index, &pending[index]));
      }
    });
  }

  /// Runs what `pending`, the statement around this point that is `index` deep, runs when left.
  fn leave(&mut self, index: usize, pending: &Pending<'m>) {
    match pending {
      Pending::Finally(body) => {
        let mut entries = self.ways_out.finally_entries.iter_mut().rev();
        if let Some((_, entries)) = entries.find(|(at, _)| *at == index) {
          entries.push(self.scope.clone());
        }
        self.infer_block(body);
      }
      Pending::Exit(manager, is_async) => self.exit_manager(manager, *is_async),
    }
  }

  /// `with`: each context manager is entered, the body runs, and each is left again.
  pub(super) fn infer_with(
    &mut self,
    is_async: bool,
    items: &'m [WithItem],
    body: &'m [Stmt],
    binds: &'m [String],
  ) -> Flow {
    // What one of them may catch of what the body raises, and go on after the statement.
    let mut caught: Option<Catches> = None;
    let mut catch = |catches: Catches| caught = Some(caught.unwrap_or_default().union(catches));
    let mut entered = 0;
    // Making a manager, or entering it, raised: the ones after it are not made, nor is the
    // body run (8.5). It goes to those entered before.
    let mut raised = None;
    for item in items {
      if raised.is_some() {
        break;
      }
      let manager = self.infer_expr(item.context);
      raised = self.raising.stopped.take();
      if raised.is_some() {
        break;
      }
      let value = if manager.instance_class().is_some() {
        let enter = if is_async { "__aenter__" } else { "__enter__" };
        self.usage.awaiting_value = is_async;
        let value = match self.call_dunder(&manager, enter, Vec::new()) {
          Some(value) => value,
          None => {
            self.used_unseen(&manager);
            Ty::External
          }
        };
        self.usage.awaiting_value = false;
        raised = self.raising.stopped.take();
        if raised.is_some() {
          break;
        }
        if !self.lets_exceptions_through(&manager, is_async) {
          catch(Catches::EXPECTED);
        }
        self.ways_out.pending.push(Pending::Exit(manager, is_async));
        entered += 1;
        value
      } else {
        // Not an object of the project: entering and leaving it is code that is not
        // followed. It is taken to let exceptions through unless it is named for catching
        // them.
        // `contextlib.suppress(...)` swallows the exceptions it is given and what inherits from
        // them, as `except` with them would (Library Reference, `contextlib.suppress`).
        if let Some(classes) = self.suppressed_by(item.context, &manager) {
          catch(classes);
        } else if self.named_for_catching(item.context) || self.may_catch(item.context, &manager, is_async) {
          catch(Catches::EXPECTED);
        }
        self.escape_expr(item.context, &manager);
        // What the stub of its class says `__enter__` returns (a file, itself).
        match manager.undeclared().0 {
          Ty::StubInstance(stub, arguments) if !is_async => {
            self.stub_method_returns(stub, arguments, "__enter__").declared_deep()
          }
          _ => Ty::External,
        }
      };
      if let Some(target) = &item.target {
        self.assign(target, value);
      }
      raised = self.raising.stopped.take();
    }
    let before = self.scope.clone();
    let suppresses = caught.is_some();
    if let Some(caught) = caught {
      crate::heap::holding();
      self.push_catching(caught, None);
      self.ways_out.abandoned.push(Vec::new());
    }
    let flow = match raised {
      Some(raised) => {
        self.scope = *raised;
        self.raise_here();
        Flow::Exit
      }
      None => self.infer_block(body),
    };
    // Raised into the manager, which may swallow it.
    if suppresses && self.raising.caught == Some(self.raising.catching.len() - 1) {
      self.raising.caught = None;
      self.abandon();
    }
    let managers = self.ways_out.pending.split_off(self.ways_out.pending.len() - entered);
    let mut end = (flow == Flow::Next).then(|| self.scope.clone());
    if suppresses {
      self.raising.catching.pop();
      let left = self.ways_out.abandoned.pop().unwrap_or_default();
      // The statement goes on from wherever the body was left.
      let held = crate::heap::held_since();
      let part_way = self.left_part_way(&before, &held, binds, end.clone(), left);
      end = Some(match end {
        Some(mut end) => {
          end.merge_as(part_way, Cause::Elsewhere);
          end
        }
        None => part_way,
      });
    }
    let Some(end) = end else {
      // Left through `return`, `break` or `raise`, which ran each `__exit__` on the way.
      return Flow::Exit;
    };
    self.scope = end;
    for manager in managers.iter().rev() {
      if let Pending::Exit(manager, is_async) = manager {
        self.exit_manager(manager, *is_async);
      }
    }
    Flow::Next
  }

  /// Runs `__exit__` of the context manager `manager`, with or without an exception; for
  /// `async with`, awaits `__aexit__`.
  fn exit_manager(&mut self, manager: &Ty, is_async: bool) {
    let passed = vec![Ty::External, Ty::External, Ty::External];
    let exit = if is_async { "__aexit__" } else { "__exit__" };
    self.usage.awaiting_value = is_async;
    let left = self.call_dunder(manager, exit, passed);
    self.usage.awaiting_value = false;
    if left.is_none() {
      self.used_unseen(manager);
    }
  }

  /// Whether what is raised in the body of a `with` on `manager` certainly goes on past it:
  /// its `__exit__` returns nothing, or false.
  fn lets_exceptions_through(&self, manager: &Ty, is_async: bool) -> bool {
    let Some(class) = self.class_of(manager) else {
      return false;
    };
    let exit = if is_async { "__aexit__" } else { "__exit__" };
    match self.class_attribute(class, exit) {
      // What awaiting it gives.
      Some(Ty::Function { id, .. }) if is_async => matches!(
        self.functions[*id].awaited_ret,
        Some(Ty::None | Ty::Bool(Some(false)))
      ),
      Some(Ty::Function { ret, .. }) => matches!(**ret, Ty::None | Ty::Bool(Some(false))),
      _ => false,
    }
  }

  /// What `context` swallows, where it makes `contextlib.suppress` with the exception classes
  /// written out.
  fn suppressed_by(&self, context: ExprId, manager: &Ty) -> Option<Catches> {
    let Ty::StubInstance(stub, _) = manager.undeclared().0 else {
      return None;
    };
    let Expr::Call { args, keywords, .. } = &self.module.exprs[context] else {
      return None;
    };
    if &*stub.name != "contextlib.suppress" || !keywords.is_empty() {
      return None;
    }
    Some(
      args
        .iter()
        .fold(Catches::default(), |caught, arg| caught.union(self.catches_of(Some(*arg)))),
    )
  }

  /// Whether the context manager `context` is called by a name that says it catches what the
  /// body raises: `pytest.raises(...)`, `self.assertRaises(...)`, `contextlib.suppress(...)`.
  fn named_for_catching(&self, context: ExprId) -> bool {
    let Expr::Call { callee, .. } = &self.module.exprs[context] else {
      return false;
    };
    let name = match &self.module.exprs[*callee] {
      Expr::Name(name) => name,
      Expr::Attribute { attr, .. } => attr,
      _ => return false,
    };
    name.starts_with("assertRaises")
      || matches!(
        name.as_str(),
        "raises" | "assert_raises" | "suppress" | "ignored"
      )
  }

  /// Whether a manager not known to be one object of the project may catch what the body
  /// raises: it may be one of several objects of the project, one of which does; it is a
  /// parameter, which may be anything; or it is made by a generator function of the project
  /// written with `@contextmanager` that wraps its `yield` in a `try` with handlers.
  fn may_catch(&self, context: ExprId, manager: &Ty, is_async: bool) -> bool {
    if let Ty::Union(members) = manager
      && members
        .iter()
        .any(|member| member.instance_class().is_some() && !self.lets_exceptions_through(member, is_async))
    {
      return true;
    }
    match &self.module.exprs[context] {
      Expr::Name(name) => self.scope.is_open_param(name),
      Expr::Call { callee, .. } => match &self.module.exprs[*callee] {
        Expr::Name(name) => self.modules.iter().any(|module| {
          module.body.iter().any(|stmt| {
            matches!(stmt, Stmt::FunctionDef(def)
              if def.name == *name && catching_context_manager(module, def))
          })
        }),
        _ => false,
      },
      _ => false,
    }
  }

  /// Whether `test` is the name `TYPE_CHECKING`, which the module binds once, by importing it
  /// from `typing` (or `typing_extensions`).
  fn names_type_checking(&self, test: ExprId) -> bool {
    const NAME: &str = "TYPE_CHECKING";
    matches!(&self.module.exprs[test], Expr::Name(name) if name == NAME)
      && !self.scope.is_local(NAME)
      && !self.module.rebound_names.iter().any(|name| name == NAME)
      && self.module.body.iter().any(|stmt| {
        matches!(stmt, Stmt::ImportFrom { level: 0, module: Some(module), names }
          if hir::TYPING_MODULES.contains(&module.as_str())
            && names.iter().any(|alias| alias.name == NAME && alias.asname.is_none()))
      })
  }

  /// Infers one of two expressions depending on `test`, whose value is not known.
  pub(super) fn infer_either(
    &mut self,
    test: ExprId,
    when_true: impl FnOnce(&mut Self) -> Ty,
    when_false: impl FnOnce(&mut Self) -> Ty,
  ) -> Ty {
    let (true_ty, true_scope, false_ty) = self.in_condition(|this| {
      let before = this.scope.clone();
      this.narrow(test, true);
      let true_ty = when_true(this);
      let true_scope = std::mem::replace(&mut this.scope, before);
      this.narrow(test, false);
      let false_ty = when_false(this);
      (true_ty, true_scope, false_ty)
    });
    let false_scope = std::mem::replace(&mut self.scope, true_scope);
    self
      .scope
      .merge_as(false_scope, Cause::Ordinary(self.depth()));
    self.scope.leave_conditions(self.depth());
    self.join(&true_ty, &false_ty)
  }

  pub(super) fn infer_while(&mut self, test: ExprId, body: &'m [Stmt], orelse: &'m [Stmt]) -> Flow {
    let test_ty = self.read_only(test);
    let truth = self.truth_of(test, &test_ty);
    if truth == Some(false) {
      return self.infer_block(orelse);
    }
    // `while True:` is only left through `break`, if at all: its `else` never runs.
    let constant = matches!(
      &self.module.exprs[test],
      Expr::Bool(true) | Expr::Int(1..) | Expr::Str(_)
    ) && truth == Some(true);
    let has_else = !orelse.is_empty() && !constant;
    self.loops.last_breaks.clear();
    self.infer_loop(
      LoopKey::Written(self.current, test),
      |this| {
        this.read_only(test);
        this.narrow(test, true);
        this.infer_block(body)
      },
      |_| {},
      LoopExit {
        // Kept apart, so that what reaches the test can be told from what breaks out.
        breaks_apart: !constant,
        at_least_once: false,
      },
    );
    if !constant {
      // The loop ends, and its `else` runs, only when the test comes out false (8.2): on every
      // path that reaches it, from before the loop and from the end of each iteration. A
      // `break` leaves it without the test.
      self.narrow(test, false);
      return self.infer_loop_else(if has_else { orelse } else { &[] }, Flow::Next);
    }
    if constant {
      let mut breaks = std::mem::take(&mut self.loops.last_breaks).into_iter();
      let Some(first) = breaks.next() else {
        return Flow::Exit;
      };
      self.scope = first;
      for state in breaks {
        self.scope.merge_as(state, Cause::Ordinary(self.depth()));
      }
      self.scope.leave_conditions(self.depth());
    }
    Flow::Next
  }

  pub(super) fn infer_for(
    &mut self,
    target: &'m AssignTarget,
    iter: ExprId,
    body: &'m [Stmt],
    orelse: &'m [Stmt],
  ) -> Flow {
    self.reversed_items = None;
    if !leaves_early(body) && !raises(body) {
      self.runs_through(iter);
    }
    let iter_ty = self.read_only(iter);
    let iter_ty = self.gone_through(iter_ty);
    // `reversed(t)` made here, `t` a tuple: nothing else can take items from the iterator, so
    // the body runs for each of `t`'s items, last first.
    let reversed = match (&self.module.exprs[iter], self.reversed_items.take()) {
      (
        Expr::Call {
          callee,
          args,
          keywords,
        },
        Some((given, items)),
      ) if keywords.is_empty()
        && matches!(args.as_slice(), [arg] if self.here(*arg) == given)
        && matches!(&self.module.exprs[*callee], Expr::Name(name) if name == "reversed" && self.names_builtin(*callee, "reversed"))
        && !items.is_empty()
        && items.len() <= MAX_EACH =>
      {
        Some(items.into_iter().map(|item| (item, true)).collect())
      }
      _ => None,
    };
    // It raises `TypeError` before the body runs, or anything after the loop.
    if self.is_iterable(&iter_ty) == Some(false) {
      let message = format!("`{}` is not iterable", self.show(&iter_ty));
      self.error(Rule::NotIterable, message, self.module.span(iter));
      self.raise_here();
      return Flow::Exit;
    }
    let early = leaves_early(body);
    let has_else = !orelse.is_empty();
    self.loops.last_breaks.clear();
    // Through a tuple, a dict followed key by key, or a list whose items are known: the body
    // runs for each in turn.
    let each = match reversed.or_else(|| self.items_one_by_one(&iter_ty)) {
      Some(items) => Some(Each::Items(items)),
      None => match (&iter_ty, self.load(&iter_ty)) {
        (Ty::Ref(_), Ty::List(_, Some(items))) if !items.is_empty() => {
          Some(Each::List(iter_ty.clone()))
        }
        _ => None,
      },
    };
    // What it goes through, if a dict, set or list whose size the body may change.
    let iterated = self.iterated(iter, &iter_ty, target);
    let object = iterated.as_ref().map(|iterated| iterated.object);
    if let Some(iterated) = iterated {
      self.iterating.push(iterated);
    }
    let flow = match each {
      Some(each) => self.infer_each(target, iter, each, body, early, has_else),
      None => self.infer_for_with(target, iter, iter_ty, early, has_else, &mut |this| this.infer_block(body)),
    };
    if let Some(object) = object {
      self.iterating.pop();
      self.scope.forget_resized(object);
    }
    if has_else {
      return self.infer_loop_else(orelse, flow);
    }
    flow
  }

  /// `for name in C.__dict__` (or `C.__dict__.keys()`), `C` a class of the standard library or
  /// one of several: what `name` is bound to is a name the class itself defines (iterating a
  /// class's namespace gives its names). Kept as a fact about `name` (see `Scope::named_from`).
  fn note_names_from(&mut self, target: &AssignTarget, iter: ExprId) {
    let AssignTarget::Name(name) = target else {
      return;
    };
    let exprs = &self.module.exprs;
    let dict = match &exprs[iter] {
      Expr::Call {
        callee,
        args,
        keywords,
      } if args.is_empty() && keywords.is_empty() => match &exprs[*callee] {
        Expr::Attribute { object, attr } if attr == "keys" => *object,
        _ => return,
      },
      _ => iter,
    };
    let Expr::Attribute { object, attr } = &exprs[dict] else {
      return;
    };
    if attr != "__dict__" {
      return;
    }
    let Some(held) = self.peek_value(*object) else {
      return;
    };
    let members = match held {
      Ty::Union(members) => members.into_vec(),
      other => vec![other],
    };
    let mut classes = Vec::new();
    for member in members {
      match &member {
        Ty::Stub(stub) if matches!(&*self.stdlib.get(stub.id), crate::stubs::StubItem::Class { .. }) => {
          classes.push(member.clone());
        }
        _ => return,
      }
    }
    self.scope.note_named_from(name, classes);
  }

  /// What going through `iterable` gives, item by item, when that is known: it is a tuple, or a
  /// dict followed key by key, or a view of one. Each item comes with whether it is certainly
  /// there.
  fn items_one_by_one(&self, iterable: &Ty) -> Option<Vec<(Ty, bool)>> {
    if let Ty::Tuple(items) = iterable {
      if items.is_empty() || items.len() > MAX_EACH {
        return None;
      }
      return Some(items.iter().map(|item| (item.clone(), true)).collect());
    }
    if let Ty::Range(numbers) = iterable {
      if numbers.is_empty() || numbers.len() > MAX_EACH {
        return None;
      }
      return Some(
        numbers
          .iter()
          .map(|number| (Ty::Int(Some(*number)), true))
          .collect(),
      );
    }
    // A set's one member: with more, which comes first is not known.
    if let Some(members) = self.members_of(iterable) {
      return match members.iter().next() {
        Some((member, entry)) if members.len() == 1 => Some(vec![(member.ty(), entry.present)]),
        _ => None,
      };
    }
    let (dict, of) = match iterable {
      // An iterator gives its items as they are.
      Ty::View(_, ViewOf::Iterator(_)) => return None,
      Ty::View(dict, of) => (self.load(dict), *of),
      dict => match self.held_dict_for(dict, "__iter__") {
        // An object that is a dict: the keys of the dict it holds.
        Some(held) => (self.load(&held), ViewOf::Keys),
        None => (self.load(dict), ViewOf::Keys),
      },
    };
    let entries = dict.entries()?;
    if entries.is_empty() || entries.len() > MAX_EACH {
      return None;
    }
    Some(
      entries
        .iter()
        .map(|(name, entry)| {
          let key = name.ty();
          let item = match of {
            ViewOf::Keys => key,
            ViewOf::Values => entry.value.clone(),
            ViewOf::Items => Ty::Tuple(vec![key, entry.value.clone()]),
            ViewOf::Iterator(_) => unreachable!("an iterator is not gone through key by key"),
          };
          // A key the dict may take to be the same as another may not be one of its own.
          let own = !entries.keys().any(|other| name.may_equal(other));
          (item, entry.present && own)
        })
        .collect(),
    )
  }

  /// A `for` loop whose items are known one by one: the body runs for each in turn, from what
  /// the last left, as Python runs it; for one that may not be there, or may not. With
  /// `keep_breaks` (the loop has an `else`), the paths that break out are left in
  /// `Loops::last_breaks`; otherwise they are joined into the state past the loop.
  fn infer_each(
    &mut self,
    target: &'m AssignTarget,
    iter: ExprId,
    each: Each,
    body: &'m [Stmt],
    early: bool,
    keep_breaks: bool,
  ) -> Flow {
    let reported = self.diagnostics[self.current].items.len();
    let mut breaks = Vec::new();
    let mut flow = Flow::Next;
    let mut index = 0;
    loop {
      // The next item. A list is gone through by index, as Python does, and sees what the
      // body put in it; one whose items are no longer known, or that keeps growing, is gone
      // through from here as any loop is.
      let (item, present) = match &each {
        Each::Items(items) => match items.get(index) {
          Some(item) => item.clone(),
          None => break,
        },
        Each::List(list) => match self.load(list) {
          Ty::List(_, Some(items)) if index >= items.len() => break,
          Ty::List(_, Some(items)) if index < MAX_EACH => (items[index].clone(), true),
          _ => {
            let list = list.clone();
            self.infer_for_with(target, iter, list, early, true, &mut |this| {
              this.infer_block(body)
            });
            breaks.append(&mut self.loops.last_breaks);
            break;
          }
        },
      };
      index += 1;
      let skipped = (!present).then(|| self.scope.clone());
      let mut step = |this: &mut Self| {
        this.step_begins();
        this.assign(target, item.clone());
        this.infer_block(body)
      };
      let after = self.in_condition_if(!present, |this| this.infer_iteration(&mut step, &|_| {}, true));
      breaks.append(&mut self.loops.last_breaks);
      // It raised, into a handler around the loop: there is no next step.
      if self.raising.caught.is_some() {
        flow = Flow::Exit;
        break;
      }
      match (after, skipped) {
        (Some(after), None) => self.scope = after,
        (Some(after), Some(skipped)) => {
          self.scope = skipped;
          self.scope.merge_as(after, Cause::Ordinary(self.depth()));
          self.scope.leave_conditions(self.depth());
        }
        // Not there, or the body did not get to its end.
        (None, Some(skipped)) => self.scope = skipped,
        (None, None) => {
          flow = Flow::Exit;
          break;
        }
      }
    }
    self.merge_repeated(reported);
    if keep_breaks {
      self.loops.last_breaks = breaks;
      return flow;
    }
    let mut breaks = breaks.into_iter();
    if flow == Flow::Exit {
      let Some(first) = breaks.next() else {
        return Flow::Exit;
      };
      self.scope = first;
    }
    for state in breaks {
      self.scope.merge_as(state, Cause::Ordinary(self.depth()));
    }
    self.scope.leave_conditions(self.depth());
    Flow::Next
  }

  /// Makes one of what the body of a loop run item by item reported more than once at the
  /// same place, since `reported`: the types revealed there are joined.
  fn merge_repeated(&mut self, reported: usize) {
    let items = &mut self.diagnostics[self.current].items;
    let repeated = items.split_off(reported.min(items.len()));
    let mut merged: Vec<diagnostics::Diagnostic> = Vec::new();
    for diagnostic in repeated {
      let same = merged.iter_mut().find(|kept| {
        kept.span == diagnostic.span
          && kept.rule == diagnostic.rule
          && (kept.message == diagnostic.message || kept.rule == Rule::RevealType)
      });
      match same {
        Some(kept) if kept.message != diagnostic.message => {
          let shown = |message: &str| {
            message
              .strip_prefix("revealed type: `")
              .and_then(|rest| rest.strip_suffix('`'))
              .map(str::to_string)
          };
          if let (Some(mine), Some(theirs)) = (shown(&kept.message), shown(&diagnostic.message))
            && !mine.split(" | ").any(|part| part == theirs)
          {
            kept.message = format!("revealed type: `{mine} | {theirs}`");
          }
        }
        Some(_) => {}
        None => merged.push(diagnostic),
      }
    }
    items.extend(merged);
  }

  /// A loop's `else`, run on the path that left the loop without `break` (`self.scope`, as
  /// [`Self::infer_loop`] leaves it when it keeps the breaks apart, if `ended` says a path
  /// does), then joined with the paths that broke out of it.
  fn infer_loop_else(&mut self, orelse: &'m [Stmt], ended: Flow) -> Flow {
    let breaks = std::mem::take(&mut self.loops.last_breaks);
    let flow = if ended == Flow::Exit {
      Flow::Exit
    } else {
      // With a `break` reached, the `else` may not run.
      self.in_condition_if(!breaks.is_empty(), |this| this.infer_block(orelse))
    };
    let mut breaks = breaks.into_iter();
    if flow == Flow::Exit {
      let Some(first) = breaks.next() else {
        return Flow::Exit;
      };
      self.scope = first;
    }
    for state in breaks {
      self.scope.merge_as(state, Cause::Ordinary(self.depth()));
    }
    self.scope.leave_conditions(self.depth());
    Flow::Next
  }

  /// A comprehension is its `for` clauses nested, with the element produced innermost. Its
  /// variables are its own: whatever the names meant before, they mean again afterwards.
  /// `now` when it is a generator expression that is gone through where it is written;
  /// `Usage::stops_when` when that is `any` (`true`) or `all` (`false`), which stop at the first item
  /// that is that truthy.
  pub(super) fn infer_comprehension(
    &mut self,
    comprehension: &'m Comprehension,
    now: bool,
    into_dict: bool,
    stops_when: Option<bool>,
  ) -> Ty {
    // The first iterable is evaluated outside the comprehension, where its variables do not
    // exist yet: `[i for i in range(i)]` reads the `i` around it.
    let first = comprehension
      .clauses
      .first()
      .map(|clause| self.read_only(clause.iter));
    // A generator expression held in a name until the one place it can be gone through: the
    // rest runs there, if at all.
    if comprehension.kind == ComprehensionKind::Generator
      && !now
      && let Some(read) = comprehension.held_until
    {
      let key = (self.current, self.scope.current_frame().activation, read);
      self.held_generators.insert(key, (comprehension, first));
      return Ty::Iterator(Box::new(Ty::External));
    }
    self.comprehension_from(comprehension, first, now, into_dict, stops_when)
  }

  /// [`TyCheck::infer_comprehension`], once its first iterable has given `first`.
  pub(super) fn comprehension_from(
    &mut self,
    comprehension: &'m Comprehension,
    first: Option<Ty>,
    now: bool,
    into_dict: bool,
    stops_when: Option<bool>,
  ) -> Ty {
    let mut names: Vec<&str> = Vec::new();
    for clause in &comprehension.clauses {
      match &clause.target {
        AssignTarget::Name(name) => names.push(name),
        AssignTarget::Tuple { names: parts, .. } => names.extend(parts.iter().map(String::as_str)),
        _ => {}
      }
    }
    if comprehension.leaks {
      names.clear();
    }
    let hidden = self.scope.hide_locals(&names);
    // Through what is known item by item, a list or dict made one item at a time; a generator
    // gone through at once, what it gives one at a time.
    let at_once = comprehension.kind != ComprehensionKind::Generator || now;
    let first = match first {
      Some(first) if at_once => Some(self.gone_through(first)),
      first => first,
    };
    if at_once
      && let Some(first) = &first
      && let Some(made) = self.comprehension_by_item(comprehension, first, into_dict, stops_when)
    {
      self.scope.restore_locals(hidden);
      return made;
    }
    let mut produced = (Ty::Never, Ty::Never);
    if comprehension.kind == ComprehensionKind::Generator && now {
      // `any` or `all` leave the loop after an element that may decide, as a `break` would:
      // what follows starts from there, and later elements need provide nothing.
      let go_through = |this: &mut Self| this.infer_clauses(comprehension, 0, first, &mut produced);
      self.with(|this| &mut this.usage.stopping, stops_when, go_through);
      // Where no item decides, they go through what it goes through to the end.
      if stops_when.is_some()
        && let Some(first) = comprehension.clauses.first()
        && let Expr::Name(name) = &self.module.exprs[first.iter]
      {
        self.pass_unless_decided(name, first.iter);
      }
    } else if comprehension.kind == ComprehensionKind::Generator {
      // A generator expression runs as it is consumed, if it is: what it does, and what it
      // requires of the parameters it uses, may not happen. Only its first iterable is
      // evaluated, and asked for an iterator, where the expression is written.
      if let Some(first) = comprehension.clauses.first() {
        // What its elements must provide is only what the expression uses if it runs.
        if let Expr::Name(name) = &self.module.exprs[first.iter] {
          if self.scope.constrain_param_elements(name, &Ty::External) {
            self.note_use(first.iter, Need::Iterate);
          }
          // It goes through it as it is gone through, if at all.
          self.go_through(name, first.iter, false);
        }
      }
      // What it does may happen, or not. What it gives is not known: by the time it runs,
      // anything it reads may hold something else.
      // What fails in it fails when it is gone through, if it is: not in a call being
      // followed. Where it is written, a call in it that fails if made is still reported.
      let before = self.scope.clone();
      let mut done = (Ty::Never, Ty::Never);
      let later = self.running_later + 1;
      self.quietly_if(self.following.depth > 0, |this| {
        let go_through = |this: &mut Self| this.infer_clauses(comprehension, 0, first, &mut done);
        this.with(|this| &mut this.running_later, later, go_through)
      });
      self.scope.merge_as(before, Cause::Elsewhere);
      produced = (Ty::External, Ty::External);
    } else {
      self.infer_clauses(comprehension, 0, first, &mut produced);
    }
    self.scope.restore_locals(hidden);

    let (mut element, mut value) = produced;
    self.scope.heap.compact(&mut element);
    self.scope.heap.compact(&mut value);
    match comprehension.kind {
      ComprehensionKind::List => self.alloc(Ty::List(Box::new(element), None)),
      ComprehensionKind::Set => self.alloc(Ty::Set(SetKind::Set, Box::new(element), None)),
      ComprehensionKind::Dict => self.alloc(Ty::dict(element, value)),
      // TODO: a generator expression runs as it is consumed, not where it is written.
      ComprehensionKind::Generator => Ty::Iterator(Box::new(element)),
    }
  }

  /// A comprehension over what is known item by item, through each of its `for`s: each item
  /// in turn, its conditions decided for it, gives an item of the list, or an entry of the
  /// dict. An item that may not be there gives an entry that may not be (a list's positions
  /// would not be known: none). A generator given to `dict` at once (`into_dict`) gives the
  /// dict its pairs make; one gone through at once otherwise, a tuple of what it gives.
  /// `None`, with the state as it was, if a condition is not decided or the items are not
  /// known.
  fn comprehension_by_item(
    &mut self,
    comprehension: &'m Comprehension,
    first: &Ty,
    into_dict: bool,
    stops_when: Option<bool>,
  ) -> Option<Ty> {
    let before = self.scope.clone();
    let mut made = Vec::new();
    let mut stop = Stop {
      when: stops_when,
      ..Stop::default()
    };
    if !self.by_item_from(comprehension, 0, Some(first.clone()), true, &mut made, &mut stop) {
      self.scope = before;
      return None;
    }
    // `any` or `all` may have stopped after any item that may have decided: what follows
    // starts from there too.
    if !stop.may_have.is_empty() {
      for state in std::mem::take(&mut stop.may_have) {
        self.scope.merge_as(state, Cause::Ordinary(self.depth()));
      }
      self.scope.leave_conditions(self.depth());
    }
    let all_present = made.iter().all(|(_, _, present)| *present);
    let kind = match comprehension.kind {
      ComprehensionKind::Generator if into_dict => ComprehensionKind::Dict,
      kind => kind,
    };
    // A pair a generator gives is the key and the value.
    let made: Vec<(Ty, Option<Ty>, bool)> = match comprehension.kind {
      ComprehensionKind::Generator if into_dict => {
        let mut pairs = Vec::new();
        for (element, _, present) in made {
          match self.load(&element) {
            Ty::Tuple(pair) if pair.len() == 2 => {
              pairs.push((pair[0].clone(), Some(pair[1].clone()), present));
            }
            _ => {
              self.scope = before;
              return None;
            }
          }
        }
        pairs
      }
      _ => made,
    };
    if !matches!(kind, ComprehensionKind::Dict | ComprehensionKind::Set) && !all_present {
      self.scope = before;
      return None;
    }
    Some(match kind {
      ComprehensionKind::List => self.alloc(Ty::list_of(
        made.into_iter().map(|(element, ..)| element).collect(),
      )),
      ComprehensionKind::Generator => {
        Ty::Tuple(made.into_iter().map(|(element, ..)| element).collect())
      }
      ComprehensionKind::Set => {
        let elements: Vec<Ty> = made.iter().map(|(element, ..)| element.clone()).collect();
        let elements = super::collections::element_of(elements);
        let set = self.set_holding(SetKind::Set, made.into_iter().map(|(element, _, present)| (element, present)), elements);
        self.alloc(set)
      }
      ComprehensionKind::Dict => {
        let mut entries = Some(crate::ty::Entries::default());
        let mut keys = Vec::new();
        let mut values = Vec::new();
        for (key, value, present) in made {
          let value = value.unwrap_or(Ty::External);
          match (crate::ty::Key::of(&key), &mut entries) {
            // What one that may not be there puts under a key: what was there may be kept.
            (Some(name), Some(entries)) => {
              let entry = match entries.get(&name) {
                Some(old) if !present => crate::ty::Entry {
                  value: old.value.join(&value),
                  present: old.present,
                },
                _ => crate::ty::Entry {
                  value: value.clone(),
                  present,
                },
              };
              entries.insert(name, entry);
            }
            _ => entries = None,
          }
          keys.push(key);
          values.push(value);
        }
        self.alloc(match entries.filter(|entries| entries.len() <= MAX_EACH) {
          Some(entries) => Ty::dict_of(entries),
          None => Ty::dict(
            super::collections::element_of(keys),
            super::collections::element_of(values),
          ),
        })
      }
    })
  }

  /// Goes through the items of clause `index` of `comprehension` (`iter_ty`, if its iterable
  /// was evaluated already) and those inside it, pushing what each gives with whether it is
  /// certainly given. `false` if the items are not known or a condition is not decided.
  fn by_item_from(
    &mut self,
    comprehension: &'m Comprehension,
    index: usize,
    iter_ty: Option<Ty>,
    present: bool,
    made: &mut Vec<(Ty, Option<Ty>, bool)>,
    stop: &mut Stop,
  ) -> bool {
    let Some(clause) = comprehension.clauses.get(index) else {
      let element = self.infer_expr(comprehension.element);
      if let Some(when) = stop.when {
        match self.truth_of(comprehension.element, &element) {
          Some(truth) if truth == when => stop.stopped = present,
          Some(_) => {}
          // It may stop here, or go on to the next.
          None => stop.may_have.push(self.scope.clone()),
        }
        // One that may not be there may or may not have stopped it.
        if !present && self.truth_of(comprehension.element, &element) == Some(when) {
          stop.may_have.push(self.scope.clone());
        }
      }
      let value = comprehension.value.map(|value| self.infer_expr(value));
      made.push((element, value, present));
      return made.len() <= MAX_EACH;
    };
    let iter_ty = match iter_ty {
      Some(first) => first,
      None => {
        let iter_ty = self.infer_expr(clause.iter);
        self.gone_through(iter_ty)
      }
    };
    let items: Vec<(Ty, bool)> = match self.items_one_by_one(&iter_ty) {
      Some(items) => items,
      None => match self.load(&iter_ty) {
        Ty::List(_, Some(items)) if items.len() <= MAX_EACH => {
          items.into_inner().into_iter().map(|item| (item, true)).collect()
        }
        // Nothing to go through.
        Ty::Tuple(items) if items.is_empty() => Vec::new(),
        Ty::Range(numbers) if numbers.is_empty() => Vec::new(),
        Ty::List(_, Some(items)) if items.is_empty() => Vec::new(),
        _ => return false,
      },
    };
    'items: for (item, there) in items {
      self.assign(&clause.target, item);
      for condition in &clause.conditions {
        let tested = self.read_only(*condition);
        match self.truth_of(*condition, &tested) {
          Some(true) => {}
          Some(false) => continue 'items,
          None => return false,
        }
      }
      if !self.by_item_from(comprehension, index + 1, None, present && there, made, stop) {
        return false;
      }
      // Decided: nothing after it is gone through.
      if stop.stopped {
        break;
      }
    }
    true
  }

  /// Infers the clauses of `comprehension` from `index` inwards, joining what each iteration
  /// produces into `produced` (the element, and the value for a dict). `iter_ty` is what the
  /// iterable of clause `index` gave, if it was evaluated already.
  fn infer_clauses(
    &mut self,
    comprehension: &'m Comprehension,
    index: usize,
    iter_ty: Option<Ty>,
    produced: &mut (Ty, Ty),
  ) {
    let Some(clause) = comprehension.clauses.get(index) else {
      // A comprehension inside the element is gone through on its own terms.
      let stopping = self.usage.stopping.take();
      let element = self.infer_expr(comprehension.element);
      self.usage.stopping = stopping;
      if let Some(when) = stopping
        && self.truth_of(comprehension.element, &element) != Some(!when)
        && let Some(exits) = self.ways_out.loop_exits.last_mut()
      {
        exits.push((self.scope.clone(), true));
      }
      produced.0 = Ty::union([std::mem::replace(&mut produced.0, Ty::Never), element]);
      if let Some(value) = comprehension.value {
        let value = self.infer_expr(value);
        produced.1 = Ty::union([std::mem::replace(&mut produced.1, Ty::Never), value]);
      }
      return;
    };
    let iter_ty = iter_ty.unwrap_or_else(|| self.infer_expr(clause.iter));
    // Gone through by `any` or `all`, it may stop before every element has been.
    let early = self.usage.stopping.is_some();
    self.infer_for_with(
      &clause.target,
      clause.iter,
      iter_ty,
      early,
      false,
      &mut |this| {
        // An iteration produces an element only if every condition holds. `skipped` is the
        // state on the path where one does not: taken once the first condition that could fail
        // has been evaluated, since evaluating it happens either way.
        let mut skipped = None;
        let mut excluded = false;
        for condition in &clause.conditions {
          let condition_ty = this.read_only(*condition);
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
          this.infer_clauses(comprehension, index + 1, None, produced);
        }
        if let Some(skipped) = skipped {
          this.scope.merge_as(skipped, Cause::Ordinary(this.depth()));
        }
        Flow::Next
      },
    );
  }

  /// What going through `ty` goes through (3.3.7): for an object whose `__iter__` returns `iter(x)`,
  /// which gives the items of `x` from its first, that `x`, or the iterator it gave where that is made
  /// some other way; anything else is gone through itself.
  pub(super) fn gone_through(&mut self, ty: Ty) -> Ty {
    let Some(class) = self.exact_instance(&ty) else {
      return ty;
    };
    let Some(Ty::Function { id, .. }) = self.class_attribute(class, "__iter__") else {
      return ty;
    };
    let (def, module) = (self.def(*id), &self.modules[self.functions[*id].module]);
    // An iterator kept elsewhere may have been gone through in part.
    let made_there = |value: &ExprId| match &module.exprs[*value] {
      Expr::Call { callee, args, keywords } => {
        matches!(&module.exprs[*callee], Expr::Name(name) if name == "iter" && !module.bound_names.contains(name))
          && args.len() == 1
          && keywords.is_empty()
      }
      _ => false,
    };
    let returns_it = match def.body.as_slice() {
      [before @ .., Stmt::Return { value: Some(value) }] => {
        before.iter().all(|stmt| matches!(stmt, Stmt::Assign { .. } | Stmt::Expr(_))) && made_there(value)
      }
      _ => false,
    };
    if !returns_it || def.is_decorated || def.is_deferred {
      return ty;
    }
    match self.call_dunder(&ty, "__iter__", Vec::new()) {
      Some(Ty::View(source, ViewOf::Iterator(IterOf::Elements))) => *source,
      // `__iter__` is called once: the iterator it gave is what is gone through.
      Some(iterator @ (Ty::Iterator(_) | Ty::Iterable(_) | Ty::View(..))) => iterator,
      Some(iterator @ (Ty::Ref(_) | Ty::Union(_))) if self.is_iterable(&iterator) == Some(true) => iterator,
      _ => ty,
    }
  }

  /// What going through an instance gives: its class's `__iter__` is called, and what that
  /// returns is asked for its next item until it has none; or, without one, `__getitem__` with
  /// successive indexes. `None` when `ty` is not an instance whose class has either.
  pub(super) fn elements_through_methods(&mut self, ty: &Ty) -> Option<Ty> {
    self.items_asked_for(ty).map(|(elements, _)| elements)
  }

  /// [`Self::elements_through_methods`], and the iterator, if asking it for an item changes what the
  /// program holds. The program is then as it is after any number of them, whether or not the last was
  /// the end: what `__next__` did before it raised `StopIteration` is done (3.3.7).
  fn items_asked_for(&mut self, ty: &Ty) -> Option<(Ty, Option<Ty>)> {
    // An object that is a dict: the keys of the dict it holds.
    if let Some(held) = self.held_dict_for(ty, "__iter__") {
      return Some((self.elements_of(&held), None));
    }
    // One of several, at least one of which runs code of the project's when gone through: what each
    // gives, any of them the one there is.
    if let Ty::Union(members) = ty {
      if !members.iter().any(|member| self.class_of(member).is_some()) {
        return None;
      }
      let members: Vec<Ty> = self.holding_something(members).into_iter().cloned().collect();
      let (mut elements, mut iterators) = (Vec::new(), Vec::new());
      for member in &members {
        let before = self.scope.clone();
        let asked = self.in_condition(|this| this.items_asked_for(member));
        self.scope.merge_as(before, Cause::Ordinary(self.depth()));
        self.scope.leave_conditions(self.depth());
        let (items, iterator) = asked.unwrap_or_else(|| (self.elements_of(member), None));
        elements.push(items);
        iterators.extend(iterator);
      }
      let iterators = (!iterators.is_empty()).then(|| Ty::union(iterators));
      return Some((Ty::union(elements), iterators));
    }
    let Some(iterator) = self.call_dunder(ty, "__iter__", Vec::new()) else {
      // `IndexError` is the end of it, as `StopIteration` is (3.3.7).
      let item = self.as_one_of_several(|this| this.call_dunder(ty, "__getitem__", vec![Ty::Int(None)]));
      return item.map(|item| (item, None));
    };
    // It may give one of several iterators.
    if matches!(iterator, Ty::Union(_)) {
      let asked = self.items_asked_for(&iterator);
      return asked.or_else(|| Some((self.elements_of(&iterator), None)));
    }
    let Some((mut elements, changes)) = self.next_item(&iterator) else {
      return Some((self.elements_of(&iterator), None));
    };
    if !changes {
      return Some((elements, None));
    }
    let Some(Ty::Function { id, .. }) = self.class_of(&iterator).and_then(|class| self.class_attribute(class, "__next__"))
    else {
      return Some((elements, Some(iterator)));
    };
    self.infer_loop(
      LoopKey::Asking(*id),
      |this| {
        let item = this.another_item(&iterator);
        elements = this.join(&elements, &item);
        Flow::Next
      },
      |_| {},
      LoopExit {
        breaks_apart: false,
        at_least_once: false,
      },
    );
    Some((elements, Some(iterator)))
  }

  /// What `iterator`'s `__next__` gives, if its class defines one, and whether asking it stored
  /// anything. It may raise `StopIteration` instead, and what asked goes on from there: the program is
  /// then as it is after either, or before.
  fn next_item(&mut self, iterator: &Ty) -> Option<(Ty, bool)> {
    let before = self.scope.clone();
    crate::heap::holding();
    let item = self.call_dunder(iterator, "__next__", Vec::new());
    let held = crate::heap::held_since();
    let item = item?;
    if held.is_empty() {
      return Some((item, false));
    }
    let completed = Some(self.scope.clone());
    self.scope = self.left_part_way(&before, &held, &[], completed, Vec::new());
    Some((item, true))
  }

  /// [`Self::next_item`] asked again, if it is: what fails in it was reported the first time.
  fn another_item(&mut self, iterator: &Ty) -> Ty {
    let several = match iterator {
      Ty::Union(members) => members.to_vec(),
      one => vec![one.clone()],
    };
    let items = several.iter().filter_map(|iterator| {
      let asked = self.in_condition(|this| this.quietly(|this| this.next_item(iterator)));
      self.scope.leave_conditions(self.depth());
      asked.map(|(item, _)| item)
    });
    Ty::union(items.collect::<Vec<Ty>>())
  }

  /// A `for` loop over `iter`, which gave `iter_ty`, binding `target`, whose body is inferred
  /// by `body`. `early` when the body may leave the loop before the last element.
  /// `breaks_apart` as for [`Self::infer_loop`]. `Flow::Exit` if no path gets past the loop
  /// (by `break` either, unless `breaks_apart`).
  fn infer_for_with(
    &mut self,
    target: &'m AssignTarget,
    iter: ExprId,
    iter_ty: Ty,
    early: bool,
    breaks_apart: bool,
    body: &mut dyn FnMut(&mut Self) -> Flow,
  ) -> Flow {
    let module = self.module;
    if self.is_iterable(&iter_ty) == Some(false) {
      self.error(
        Rule::NotIterable,
        format!("`{}` is not iterable", self.show(&iter_ty)),
        module.span(iter),
      );
    }
    let (mut element, asked) = self
      .items_asked_for(&iter_ty)
      .unwrap_or_else(|| (self.elements_of(&iter_ty), None));
    // Nothing to loop over: the body does not run.
    let loaded = match &iter_ty {
      Ty::View(..) => iter_ty.clone(),
      iter_ty => self.load(iter_ty),
    };
    let empty = match &loaded {
      Ty::Tuple(items) => items.is_empty(),
      Ty::Range(numbers) => numbers.is_empty(),
      Ty::Str(Some(text)) => text.is_empty(),
      Ty::List(elements, _) | Ty::Set(_, elements, _) => **elements == Ty::Never,
      Ty::Dict { key, .. } => **key == Ty::Never,
      // The keys, values or items of a dict that holds nothing.
      Ty::View(dict, part) if part.of_dict() => {
        matches!(self.load(dict), Ty::Dict { key, .. } if *key == Ty::Never)
      }
      // What it gives is nothing at all (`sorted(set())`).
      _ => element == Ty::Never,
    };
    if empty {
      return Flow::Next;
    }
    // A tuple or string of known length that is not empty: the body runs at least once.
    let at_least_once = matches!(&self.load(&iter_ty), Ty::Tuple(_) | Ty::Str(Some(_)))
      || self.members_of(&iter_ty).is_some_and(|members| members.values().any(|member| member.present));
    // The collection being looped over, if the body can change it under the name it has here.
    let looped = match &module.exprs[iter] {
      Expr::Name(name) if iter_ty.instance_class().is_none() => iter_ty.object_ref().map(|object| (name, object)),
      _ => None,
    };

    // Looping over a parameter: the loop variable stands for its elements, and how the body
    // uses it is what the elements must provide.
    let parameter = match &module.exprs[iter] {
      Expr::Name(name) if self.scope.is_open_param(name) => Some(name),
      _ => None,
    };
    // Whether it was gone through to the end before is asked as the loop starts; that it is now,
    // once the loop is done: its body runs while the loop is still going through it, and may
    // take items from it itself.
    let gone_through = match &module.exprs[iter] {
      Expr::Name(name) => {
        self.go_through(name, iter, false);
        (!early).then_some(name)
      }
      _ => None,
    };
    let loop_variable = match (parameter, target) {
      (Some(parameter), AssignTarget::Name(variable)) => {
        // Required even if the loop runs zero times: recorded before the body is looked at.
        if self.scope.constrain_param_elements(parameter, &Ty::Never) {
          self.note_use(iter, Need::Items(variable.clone()));
        }
        Some((parameter, variable))
      }
      (Some(parameter), _) => {
        // Unpacked elements are not followed further.
        if self.scope.constrain_param_elements(parameter, &Ty::External) {
          self.note_use(iter, Need::Iterate);
        }
        None
      }
      (None, _) => None,
    };

    let flow = self.infer_loop(
      LoopKey::Written(self.current, iter),
      |this| {
        this.step_begins();
        // The next item is asked for after what the body did.
        if let Some(iterator) = &asked {
          let item = this.another_item(iterator);
          element = this.join(&element, &item);
        }
        let followed = loop_variable
          .is_some_and(|(parameter, variable)| this.scope.open_element(parameter, variable, early));
        if !followed {
          // What it holds now, which the body may have added to since the loop started. So
          // with an iterator, which reads what it was made from as it is gone through.
          let current = looped
            .and_then(|(name, object)| {
              let now = this.scope.lookup(name)?;
              (now.object_ref() == Some(object)).then(|| this.elements_of(now))
            })
            .or_else(|| {
              matches!(iter_ty, Ty::View(_, ViewOf::Iterator(_))).then(|| this.elements_of(&iter_ty))
            });
          this.assign(target, current.unwrap_or_else(|| element.clone()));
          this.note_names_from(target, iter);
        }
        body(this)
      },
      |scope| {
        if let Some((_, variable)) = loop_variable {
          scope.close_element(variable);
        }
      },
      LoopExit {
        breaks_apart,
        at_least_once,
      },
    );
    if let Some(name) = gone_through {
      self.went_through(name);
    }
    flow
  }

  /// A step of a loop begins: for the dict, set or list it goes through, if any, what changes
  /// its size counts from here, and so do the tests of unknown outcome.
  fn step_begins(&mut self) {
    let depth = self.ways_out.loop_exits.len();
    let conditional = self.conditional;
    let Some(iterated) = self.iterating.last_mut().filter(|iterated| iterated.depth + 1 == depth) else {
      return;
    };
    iterated.conditional = conditional;
    let object = iterated.object;
    self.scope.forget_resized(object);
  }

  /// The dict, set or list a `for` loop over `iter`, which holds `iter_ty`, goes through, if it
  /// is one of those in the store: itself, a dict's keys, values or items, or a list given to
  /// `enumerate` (not `reversed`, under which taking out the item reached skips nothing).
  fn iterated(&self, iter: ExprId, iter_ty: &Ty, target: &AssignTarget) -> Option<super::Iterated> {
    // A view of a dict a parameter is declared to be is itself taken on trust.
    let (iter_ty, _) = iter_ty.undeclared();
    let (object, view) = match iter_ty {
      Ty::Ref(object) => (*object, None),
      Ty::View(source, part) => match (&**source, part) {
        (Ty::Ref(object), part) if part.of_dict() => (*object, Some(*part)),
        (Ty::Ref(object), ViewOf::Iterator(crate::ty::IterOf::Enumerated)) => (*object, Some(*part)),
        _ => return None,
      },
      _ => return None,
    };
    // One made in a loop stands for each made there: another may be the one changed. And on
    // Python 2 a dict's `keys()`, `values()` and `items()` are lists of their own.
    let python2 = self.on_python2();
    if python2 && view.is_some_and(ViewOf::of_dict) {
      return None;
    }
    // The variable it is gone through by: itself, or the dict a view is called on.
    let named = match &self.module.exprs[iter] {
      Expr::Call { callee, .. } => match &self.module.exprs[*callee] {
        Expr::Attribute { object, .. } => *object,
        _ => iter,
      },
      _ => iter,
    };
    let name = self.place_of(named);
    let kind = match (self.load(&Ty::Ref(object)), view) {
      (Ty::Dict { .. }, None | Some(ViewOf::Keys | ViewOf::Values | ViewOf::Items)) => super::IteratedKind::Dict,
      (Ty::Set(..), None) => super::IteratedKind::Set,
      (Ty::List(..), None | Some(ViewOf::Iterator(_))) => super::IteratedKind::List,
      _ => return None,
    };
    let key = match (kind, view, target) {
      (super::IteratedKind::List, _, _) => None,
      (_, None | Some(ViewOf::Keys), AssignTarget::Name(name)) => Some(name.clone()),
      (_, Some(ViewOf::Items), AssignTarget::Tuple { names, starred: None, .. }) => names.first().cloned(),
      _ => None,
    };
    Some(super::Iterated {
      object: object.id,
      kind,
      key,
      conditional: self.conditional,
      depth: self.ways_out.loop_exits.len(),
      fn_depth: self.fn_stack.len(),
      summary: self.scope.heap.is_summary(object),
      name,
      iter: self.module.span(iter),
    })
  }

  /// The place `expr` reads, written out: a name, or attributes of one (`self.pool.items`).
  pub(super) fn place_of(&self, expr: ExprId) -> Option<String> {
    match &self.module.exprs[expr] {
      Expr::Name(name) => Some(name.clone()),
      Expr::Attribute { object, attr } => Some(format!("{}.{attr}", self.place_of(*object)?)),
      _ => None,
    }
  }

  /// At the end of a step of the loop going through `iterated`, in `states` (those that go round
  /// again): where the size of a dict or set changed, the next step raises `RuntimeError`; where
  /// items were taken out of a list, it skips the item after each.
  fn check_resized(&mut self, iterated: &super::Iterated, states: &[&Scope]) {
    let mut seen: Vec<crate::scope::Resized> = Vec::new();
    for state in states {
      for change in state.resized(iterated.object) {
        if let Some(kept) = seen.iter_mut().find(|kept| kept.module == change.module && kept.at == change.at) {
          kept.certain |= change.certain;
        } else {
          seen.push(*change);
        }
      }
    }
    // Something put in and something taken out may leave the size as it was.
    let mixed = seen.iter().any(|change| change.grows) && seen.iter().any(|change| !change.grows);
    for change in seen {
      let (rule, message) = match (iterated.kind, change.certain && !mixed) {
        (super::IteratedKind::List, _) => (
          Rule::RemovedDuringIteration,
          "this takes an item out of the list the loop is going through: the loop skips the item after it".to_string(),
        ),
        (kind, certain) => {
          let what = if kind == super::IteratedKind::Dict { "dict" } else { "set" };
          let rule = if certain { Rule::ChangedDuringIteration } else { Rule::MaybeChangedDuringIteration };
          let changes = if certain { "changes" } else { "may change" };
          (
            rule,
            format!(
              "this {changes} the size of the {what} the loop is going through: its next step raises `RuntimeError`"
            ),
          )
        }
      };
      let diagnostic = if change.module == self.current {
        diagnostics::Diagnostic::new(rule, message, change.at).with_label(iterated.iter, "the loop goes through it here")
      } else {
        diagnostics::Diagnostic::new(rule, message, iterated.iter).with_label_in(
          Some(self.index.paths[change.module].clone()),
          change.at,
          "changed here",
        )
      };
      self.report(diagnostic);
    }
  }

  /// Infers a loop body that runs any number of times, leaving `self.scope` as the state after
  /// the loop. `finish` is applied to each state that reaches the end of an iteration.
  /// `key` numbers it. `exit` says how
  /// the state past the loop is made up. `Flow::Exit` if no path gets past it
  /// (by `break` either, unless it keeps them apart).
  ///
  /// TODO: evaluate loops whose bounds are known, as calls are (opt-in, with a step budget).
  fn infer_loop(
    &mut self,
    key: LoopKey,
    mut iteration: impl FnMut(&mut Self) -> Flow,
    finish: impl Fn(&mut Scope),
    exit: LoopExit,
  ) -> Flow {
    // Find a state that covers every iteration: starting from the state before the loop, keep
    // joining in what one more iteration produces until nothing changes (`i = 0` before a loop
    // that does `i = i + 1` settles on `int`). These passes are silent; the state they start
    // from is not yet the one the body really runs in.
    // Nothing is reported or recorded during another loop's silent passes, so there the
    // covering state is all that is needed. While a call is evaluated, what fails in the loop
    // is kept for the call (it may fail on some paths), so the loop gets its pass too.
    let unobserved = self.quiet > 0;
    // A name the body binds is not bound on the way into the loop, the first time round, or
    // past it if it never goes round.
    let count = self.loops.numbers.len() as u32;
    let id = *self
      .loops
      .numbers
      .entry(key)
      .or_insert(count);
    self.loops.active.push(id);
    self.loops.runs.push(super::LoopRuns {
      loop_id: id,
      owner: self.scope.home_activation(),
      started: crate::hash::HashMap::default(),
    });
    // A loop may not run at all.
    let flow = self.in_condition(|this| {
      let entry = this.quietly(|this| this.loop_entry(id, &mut iteration, &finish, exit.breaks_apart));
      if unobserved {
        // It already includes what an iteration from it produces, and the breaks of the last
        // pass, which started from it, are those an iteration from it makes.
        this.scope = entry;
        return Flow::Next;
      }
      // The reported pass, from the covering state.
      this.scope = entry.clone();
      this.begin_pass();
      let after = this.infer_iteration(&mut iteration, &finish, exit.breaks_apart);
      this.scope = entry;
      match after {
        // The state before the loop is not one past it: an iteration followed.
        Some(after) if exit.at_least_once => this.scope = after,
        Some(after) => this.scope.merge_as(after, Cause::Loop(id)),
        // No iteration gets to its end.
        None if exit.at_least_once => return Flow::Exit,
        None => {}
      }
      Flow::Next
    });
    self.scope.leave_conditions(self.depth());
    self.loops.active.pop();
    self.loops.runs.pop();
    flow
  }

  /// The state that covers the start of every iteration of the loop numbered `id`: that before it,
  /// joined with what one more iteration leaves until nothing changes.
  fn loop_entry(
    &mut self,
    id: u32,
    iteration: &mut impl FnMut(&mut Self) -> Flow,
    finish: &impl Fn(&mut Scope),
    breaks_apart: bool,
  ) -> Scope {
    let mut entry = self.scope.clone();
    let mut stable = false;
    for _ in 0..MAX_LOOP_PASSES {
      self.scope = entry.clone();
      let mut next = entry.clone();
      self.begin_pass();
      let outer_made = crate::heap::begin_pass();
      // What breaks out does not go round again: where the loop keeps it apart, it is not part
      // of the state the iterations start from.
      let after = self.infer_iteration(iteration, finish, breaks_apart);
      let made = crate::heap::end_pass(outer_made);
      // What the pass made that its end does not have is for the loop around it to name.
      crate::heap::pass_on(
        made
          .iter()
          .filter(|(object, _)| after.as_ref().is_none_or(|after| !after.heap.has_live(object.id)))
          .copied()
          .collect(),
      );
      if let Some(mut after) = after {
        let (named, renamed) = self.pass_names(&made, &after);
        after.heap.stand_for_several(&named);
        if !renamed.is_empty() {
          after.rename_made(&renamed, &entry);
          self.carry_dict_kinds(&renamed);
        }
        crate::ty::widening_strings(|| next.merge_as(after, Cause::Loop(id)));
      }
      if next == entry {
        stable = true;
        break;
      }
      entry = next;
    }
    if !stable {
      self.loops.lost_track += 1;
      // Still changing after that many passes. What the loop would go on to change is not
      // only what changed in the last pass (a value handed along a chain of variables reaches
      // one more each pass), so nothing the program holds is taken as known.
      crate::heap::giving_up_for("changed by a loop that had not settled after 8 passes", || {
        entry.forget_all_data();
        for state in &mut self.loops.last_breaks {
          state.forget_all_data();
        }
      });
    }
    entry
  }

  /// Of the objects `made` in a silent pass through the innermost loop: those that name the
  /// place they were made in from now on (see [`Loops::pass_objects`]), the first made
  /// there, or the first since the one before is gone; and those that are to have the name
  /// the same place's object got in an earlier pass, each with that name.
  #[allow(clippy::type_complexity)]
  fn pass_names(
    &mut self,
    made: &[(crate::ty::ObjectRef, crate::heap::MadeAt)],
    after: &crate::scope::Scope,
  ) -> (Vec<crate::ty::ObjId>, Vec<(crate::ty::ObjId, crate::ty::ObjId)>) {
    let Some(runs) = self.loops.runs.last() else {
      return (Vec::new(), Vec::new());
    };
    let (loop_id, owner) = (runs.loop_id, runs.owner);
    let mut counts: crate::hash::HashMap<crate::heap::MadeAt, u32> = Default::default();
    let mut named = Vec::new();
    let mut renamed = Vec::new();
    for (object, at) in made {
      let count = counts.entry(*at).or_insert(0);
      let key = (loop_id, owner, *at, *count);
      *count += 1;
      if !after.heap.has_live(object.id) {
        continue;
      }
      // Of one kind as made: one given up on since shows nothing of what it is.
      let name = *self.loops.pass_objects.entry(key).or_insert(*object);
      if name.id == object.id {
        named.push(object.id);
      } else if name.kind == object.kind && after.heap.has_live(name.id) {
        renamed.push((object.id, name.id));
      } else {
        self.loops.pass_objects.insert(key, *object);
        named.push(object.id);
      }
    }
    (named, renamed)
  }

  /// The classes and factories of dicts renamed (see `TyCheck::dict_kinds`), kept under their
  /// new names too.
  fn carry_dict_kinds(&mut self, renamed: &[(crate::ty::ObjId, crate::ty::ObjId)]) {
    for (made, name) in renamed {
      if let Some(kind) = self.dict_kinds.get(made).cloned() {
        let joined = match self.dict_kinds.get(name) {
          Some(existing) => existing.join(&kind),
          None => kind,
        };
        self.dict_kinds.insert(*name, joined);
      }
    }
  }

  /// A new pass through the innermost loop: the runs it starts are those the last pass did.
  fn begin_pass(&mut self) {
    if let Some(runs) = self.loops.runs.last_mut() {
      runs.started.clear();
    }
  }

  /// Infers the loop body once from `self.scope`. Returns the joined state of every path that
  /// reaches the end of the iteration (including through `break` / `continue`, but not `break`
  /// if `breaks_apart`), if any does. Leaves the states of the paths that break out in
  /// `self.loops.last_breaks`.
  fn infer_iteration(
    &mut self,
    iteration: &mut impl FnMut(&mut Self) -> Flow,
    finish: &impl Fn(&mut Scope),
    breaks_apart: bool,
  ) -> Option<Scope> {
    self.ways_out.loop_exits.push(Vec::new());
    self.ways_out.loop_pending.push(self.ways_out.pending.len());
    let flow = iteration(self);
    self.ways_out.loop_pending.pop();
    let exits = self.ways_out.loop_exits.pop().unwrap();
    // The steps of a `for` loop over a dict, set or list: what changed its size on a path that
    // goes round again.
    if let Some(iterated) = self.iterating.last().filter(|iterated| iterated.depth == self.ways_out.loop_exits.len()).cloned() {
      let mut states: Vec<&Scope> = exits.iter().filter(|(_, is_break)| !*is_break).map(|(state, _)| state).collect();
      if flow == Flow::Next {
        states.push(&self.scope);
      }
      let states: Vec<Scope> = states.into_iter().cloned().collect();
      let states: Vec<&Scope> = states.iter().collect();
      self.check_resized(&iterated, &states);
    }
    self.loops.last_breaks = exits
      .iter()
      .filter(|(_, is_break)| *is_break)
      .map(|(state, _)| {
        let mut state = state.clone();
        finish(&mut state);
        state
      })
      .collect();

    // A path that breaks out does not go round again: what it went through to the end is not
    // gone through when the next iteration starts.
    let mut states = exits
      .into_iter()
      .filter(|(_, is_break)| !(breaks_apart && *is_break))
      .map(|(mut state, is_break)| {
        if is_break {
          state.forget_gone_through();
        }
        state
      });
    let mut end = match flow {
      Flow::Next => self.scope.clone(),
      Flow::Exit => states.next()?,
    };
    finish(&mut end);
    for mut state in states {
      finish(&mut state);
      end.merge_as(state, Cause::Ordinary(self.depth()));
    }
    Some(end)
  }

  /// The one thing `test` asks about, however many tests it joins.
  fn subject_of(&self, test: ExprId) -> Option<ExprId> {
    let module = self.module;
    match &module.exprs[test] {
      Expr::Unary {
        op: UnaryOp::Not,
        operand,
      } => self.subject_of(*operand),
      Expr::BoolOp { lhs, rhs, .. } => {
        let (first, second) = (self.subject_of(*lhs)?, self.subject_of(*rhs)?);
        same_expr(&module.exprs, first, second).then_some(first)
      }
      Expr::Compare { lhs, .. } => Some(*lhs),
      Expr::HasShape { subject, .. } => Some(*subject),
      Expr::Membership { element, .. } => Some(*element),
      Expr::Call { callee, args, .. }
        if matches!(&module.exprs[*callee], Expr::Name(name) if name == "isinstance") =>
      {
        args.first().copied()
      }
      Expr::Name(_) | Expr::Attribute { .. } | Expr::Named { .. } => Some(test),
      _ => None,
    }
  }

  /// `expr`, when what reading it gives is not kept between one read and the next, so that a test
  /// of it narrows nothing: a call or a subscription (`d.get("a")`, `d["a"]`), or an attribute that
  /// is not simply held (a property).
  fn read_anew(&self, expr: ExprId) -> bool {
    match &self.module.exprs[expr] {
      Expr::Call { .. } | Expr::Subscript { .. } => true,
      Expr::Attribute { .. } => self.narrowable(expr).is_none(),
      _ => false,
    }
  }

  /// Notes that a test asks about what `expr` gives. Written again, it most likely gives what
  /// passed the test, not whatever it is declared to give.
  fn note_asked(&mut self, expr: ExprId) {
    if self.read_anew(expr)
      && let Some(ctx) = self.fn_stack.last_mut()
      && !ctx.asked.contains(&expr)
    {
      ctx.asked.push(expr);
    }
  }

  /// Whether `expr`, which gave `ty`, was asked about before, written the same way, and `ty` is
  /// one of several things only declared (see [`TyCheck::note_asked`]).
  pub(super) fn asked_before(&self, expr: ExprId, ty: &Ty) -> bool {
    let Some(ctx) = self.fn_stack.last() else {
      return false;
    };
    !ctx.asked.is_empty()
      && matches!(ty, Ty::Union(members) if members.iter().any(|member| self.scope.heap.is_declared(member)))
      && self.read_anew(expr)
      && ctx
        .asked
        .iter()
        .any(|asked| *asked != expr && same_expr(&self.module.exprs, *asked, expr))
  }

  /// Updates the current path with what follows from `test` being truthy (or falsy).
  pub(super) fn narrow(&mut self, test: ExprId, truth: bool) {
    let module = self.module;
    self.decided_pass(test, truth);
    match &module.exprs[test] {
      Expr::Compare { lhs, rhs, .. } => {
        self.note_asked(*lhs);
        self.note_asked(*rhs);
      }
      Expr::Call { callee, args, .. }
        if matches!(&module.exprs[*callee], Expr::Name(name) if name == "isinstance")
          && let Some(object) = args.first() =>
      {
        self.note_asked(*object);
      }
      _ => self.note_asked(test),
    }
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

      Expr::BoolOp { lhs, rhs, .. } => self.narrow_by_either(test, *lhs, *rhs, truth),

      Expr::Compare { op, lhs, rhs } => self.narrow_by_comparison(*op, *lhs, *rhs, truth),

      Expr::Membership {
        negated,
        element,
        container,
      } => self.narrow_by_membership(*element, *container, !*negated == truth),

      Expr::Call {
        callee,
        args,
        keywords,
      } if keywords.is_empty()
        && let Expr::Attribute { object, attr: method } = &module.exprs[*callee] =>
        self.narrow_by_str_method(*object, method, args, truth),

      Expr::Call { callee, args, .. } => self.narrow_by_call(*callee, args, truth),

      Expr::HasShape { subject, shape } => self.narrow_by_shape(test, *subject, *shape, truth),


      // A truthy value is not `None`, nor `""`, `0` or `False`; a falsy list, set or dict is empty.
      _ => {
        // A name holding what a test gave is true where the test was.
        if let Expr::Name(name) = &module.exprs[test]
          && let Some(held) = self.scope.held_test(name).filter(|held| held.module == self.current).cloned()
        {
          self.with(|this| &mut this.narrowing_held, true, |this| this.narrow(held.test, truth));
        }
        let Some(target) = self.narrowable(test) else {
          return;
        };
        if truth {
          self.narrow_none_at(&target, false);
          self.narrow_members_at(&target.0, |_, member| member.undeclared().0.truthiness() != Some(false));
        } else if let (place, Ty::Union(_)) = &target {
          self.narrow_members_at(place, |this, member| !this.certainly_true(member));
        } else if let (_, Ty::Ref(object)) = &target
          // The object is, whatever it is called; one that stands for several is not known
          // to be. Tested earlier, through a name that holds what the test gave, it may have
          // been filled since.
          && !self.narrowing_held
          && !self.scope.heap.is_summary(*object)
        {
          let emptied = self.scope.heap.contents(*object).emptied();
          self.scope.heap.store(*object, emptied);
        }
      }
    }
  }

  /// One of the two holds, or fails: where both ask about the same thing, it is what either leaves
  /// of it (`isinstance(x, int) or x is None`).
  fn narrow_by_either(&mut self, test: ExprId, lhs: ExprId, rhs: ExprId, truth: bool) {
    let Some(subject) = self.subject_of(test) else {
      return;
    };
    let Some((target, ty)) = self.narrowable(subject) else {
      return;
    };
    let declared = match &ty {
      Ty::Union(members) => members.iter().any(|member| self.scope.heap.is_declared(member)),
      ty => self.scope.heap.is_declared(ty),
    };
    if !declared {
      return;
    }
    // What a side leaves only where the annotation is untrue (`x is None` with `x: C`) is
    // not taken with the other (see `Frame::contrary`).
    let name = match &target {
      Narrowed::Name(name) => Some(name.clone()),
      Narrowed::Attribute(..) => None,
    };
    let noted = |this: &Self| name.as_ref().and_then(|name| this.scope.contrary(name).cloned());
    let before = noted(self);
    self.narrow(lhs, truth);
    let first = self.narrowed_now(&target);
    let first_contrary = before.is_none() && noted(self).is_some();
    if let Some(name) = name.as_ref().filter(|_| first_contrary) {
      self.scope.forget_contrary(name);
    }
    self.set_narrowed(&target, ty);
    self.narrow(lhs, !truth);
    self.narrow(rhs, truth);
    let second_contrary = before.is_none() && noted(self).is_some();
    if let (Some(first), Some(second)) = (first, self.narrowed_now(&target)) {
      let either = match (first_contrary, second_contrary) {
        (true, false) => second,
        (false, true) => {
          if let Some(name) = &name {
            self.scope.forget_contrary(name);
          }
          first
        }
        _ => Ty::union([first, second]),
      };
      self.set_narrowed(&target, either);
    }
  }

  /// `x in ("r", "w")`: one of them, or none of them.
  fn narrow_by_membership(&mut self, element: ExprId, container: ExprId, within: bool) {
    let module = self.module;
    let (Some(target), Expr::Tuple(items) | Expr::List(items) | Expr::Set(items)) =
      (self.narrowable(element), &module.exprs[container])
    else {
      return;
    };
    let Some(values) = items
      .iter()
      .map(|item| literal_ty(&module.exprs[*item]))
      .collect::<Option<Vec<_>>>()
    else {
      return;
    };
    self.narrow_equal(&target, &values, within);
  }

  /// A method of `str` called on what holds one of several strings, with arguments written out: what
  /// it gives for each, which is all it does.
  fn narrow_by_str_method(&mut self, object: ExprId, method: &str, args: &[ExprId], truth: bool) {
    let module = self.module;
    let Some((target, _)) = self.narrowable(object) else {
      return;
    };
    let Some(pieces) = args
      .iter()
      .map(|arg| literal_piece(&module.exprs[*arg]))
      .collect::<Option<Vec<_>>>()
    else {
      return;
    };
    self.narrow_members_at(&target, |_, member| match member {
      Ty::Str(Some(value)) => match super::strings::method(value, method, &pieces) {
        super::strings::Folded::Bool(answer) => answer == truth,
        super::strings::Folded::Text(text) => text.is_empty() != truth,
        super::strings::Folded::Int(number) => (number != 0) == truth,
        _ => true,
      },
      _ => true,
    });
  }

  /// What `callable`, `hasattr`, `isinstance` and `issubclass` leave of what they are asked about.
  fn narrow_by_call(&mut self, callee: ExprId, args: &[ExprId], truth: bool) {
    let module = self.module;
    let Expr::Name(function) = &module.exprs[callee] else {
      return;
    };
    if self.scope.lookup(function).is_some() {
      // Shadowed: not the builtin.
      return;
    }
    match (function.as_str(), args) {
      // `callable(x)` is a check for one particular attribute.
      ("callable", [object]) => {
        if let Expr::Name(name) = &module.exprs[*object] {
          self.narrow_hasattr(name, crate::ty::CALL, truth);
          if truth {
            self.narrow_declared_callable(name);
          }
        } else if let Some((target, _)) = self.narrowable(*object) {
          self.narrow_members_at(&target, |this, member| this.is_callable(member) != Some(!truth));
        }
      }
      ("hasattr", [object, attr]) => {
        // The name written out, or held where it is one string known.
        let attr_name = match &module.exprs[*attr] {
          Expr::Str(attr) => Some(attr.clone()),
          Expr::Name(held) => match self.scope.lookup(held) {
            Some(Ty::Str(Some(attr))) => Some(attr.to_string()),
            _ => None,
          },
          _ => None,
        };
        match (&module.exprs[*object], attr_name) {
          (Expr::Name(name), Some(attr)) => self.narrow_hasattr(name, &attr, truth),
          (_, Some(attr)) if let Some((target, _)) = self.narrowable(*object) => {
            self.narrow_members_at(&target, |this, member| this.has_attribute(member, &attr) != Some(!truth));
          }
          _ => {}
        }
        // A name that holds one of several strings: where the test goes this way, one of
        // those `hasattr` may answer so for. Asking runs nothing, unless it is a property's.
        if let Some((target, _)) = self.narrowable(*attr)
          && let Some(object_ty) = self.peek_held(*object)
        {
          self.narrow_members_at(&target, |this, member| match member {
            Ty::Str(Some(name)) => {
              this.property_getter(&object_ty, name).is_some()
                || this.has_attribute(&object_ty, name) != Some(!truth)
            }
            _ => true,
          });
        }
        // A name not known, tested on a class: where the test is false, it is not one of the
        // class's attributes.
        if !truth
          && let Expr::Name(name) = &module.exprs[*attr]
          && let Some(Ty::Class { id, .. }) = self.peek_class(*object)
          && !matches!(self.scope.lookup(name), Some(Ty::Str(Some(_))))
        {
          self.scope.note_lacking(name, id);
        }
      }
      ("isinstance" | "issubclass", [object, class_expr]) => {
        if let Some((target, _)) = self.narrowable(*object) {
          let class = self.peek_class(*class_expr);
          if function == "issubclass" {
            self.narrow_issubclass(&target, class, truth);
          } else {
            self.narrow_isinstance(&target, *class_expr, class, truth);
          }
        }
      }
      _ => {}
    }
  }

  /// `x is y`, `x == y` and their opposites.
  fn narrow_by_comparison(&mut self, op: CompareOp, lhs: ExprId, rhs: ExprId, truth: bool) {
    let module = self.module;
    if !matches!(op, CompareOp::Is | CompareOp::Eq | CompareOp::IsNot | CompareOp::NotEq) {
      return;
    }
    let equal = matches!(op, CompareOp::Is | CompareOp::Eq) == truth;
    if self.narrow_by_type(lhs, rhs, equal) {
      return;
    }
    // Either way round: `x == "r"`, `"r" == x`.
    for (subject, other) in [(lhs, rhs), (rhs, lhs)] {
      let Some(target) = self.narrowable(subject) else {
        continue;
      };
      match &module.exprs[other] {
        Expr::None => self.narrow_none_at(&target, equal),
        // `True` and `False` are each one object: `x is False` holds of that object
        // alone (`0 is False` does not), and `x is not False` of anything else.
        Expr::Bool(value) if matches!(op, CompareOp::Is | CompareOp::IsNot) => {
          let value = *value;
          self.narrow_members_at(&target.0, |_, member| match member.undeclared().0 {
            Ty::Bool(Some(known)) => (*known == value) == equal,
            Ty::Bool(None) => true,
            // Never that object: what it may be, only where it is not asked to be it.
            Ty::None
            | Ty::Int(_)
            | Ty::Float(_)
            | Ty::Str(_) | Ty::StrAround(_)
            | Ty::Tuple(_)
            | Ty::TupleOf(_)
            | Ty::Range(_)
            | Ty::Function { .. }
            | Ty::BoundMethod { .. }
            | Ty::Class { .. }
            | Ty::Ref(_) => !equal,
            _ => true,
          });
          // A `bool` that is, or is not, the one: which of the two it is.
          self.map_members_at(&target.0, |member| match member.undeclared() {
            (Ty::Bool(None), declared) => {
              let known = Ty::Bool(Some(value == equal));
              match declared {
                true => known.declared(),
                false => known,
              }
            }
            _ => member.clone(),
          });
        }
        // `is` with a literal other than `None` asks after identity, which equal values
        // need not share.
        literal if matches!(op, CompareOp::Eq | CompareOp::NotEq) => {
          if let Some(value) = literal_ty(literal) {
            self.narrow_equal(&target, &[value], equal);
          }
        }
        // `x is sentinel`: what `x` may be, only those that may be that object where it
        // holds, and none that certainly are where it does not (6.10.3).
        Expr::Name(name) if matches!(op, CompareOp::Is | CompareOp::IsNot) => {
          if let Some(object) = self.scope.lookup(name).cloned()
            && !self.scope.heap.is_declared(&object)
          {
            self.narrow_members_at(&target.0, |this, member| {
              this.identical(member, &object).is_none_or(|same| same == equal)
            });
          }
        }
        _ => {}
      }
      return;
    }
  }

  /// `type(x) is C`, either way round: `x` is of `C` itself, not a subclass of it. False if neither
  /// side is written `type(x)`.
  fn narrow_by_type(&mut self, lhs: ExprId, rhs: ExprId, equal: bool) -> bool {
    let module = self.module;
    for (subject, other) in [(lhs, rhs), (rhs, lhs)] {
      if let Expr::Call {
        callee,
        args,
        keywords,
      } = &module.exprs[subject]
        && keywords.is_empty()
        && let [object] = args.as_slice()
        && matches!(&module.exprs[*callee], Expr::Name(name)
          if name == "type" && self.scope.lookup(name).is_none())
      {
        // A builtin class under its own name, unless the module binds the name.
        let class = self.peek_class(other).or_else(|| match &module.exprs[other] {
          Expr::Name(name)
            if super::call::BUILTIN_CLASSES.contains(&name.as_str())
              && self.scope.lookup(name).is_none()
              && !module.bound_names.contains(name) =>
          {
            self
              .stdlib
              .class_named("builtins", name)
              .map(|class| self.stdlib.value(class))
          }
          _ => None,
        });
        if let (Some(target), Some(class)) = (self.narrowable(*object), class) {
          self.narrow_members_at(&target.0, |this, member| {
            let is = match this.scope.heap.is_declared(member) {
              // What is of a class it is not declared to be of is not of that class itself.
              true => this
                .instance_of(member.undeclared().0, other, &class)
                .filter(|of| !of && this.tested_within(member, other, &class).is_empty()),
              false => this.exact_type_is(member, &class),
            };
            is.is_none_or(|is| is == equal)
          });
        }
        return true;
      }
    }
    false
  }

  /// `name` is bound to what `value` gives: if that is a test of plain names (a name itself,
  /// `bool(x)`, `not`, `and`/`or`, `is`/`==` with a literal or a name, `in` a display of
  /// literals, `isinstance`, `hasattr`, `callable`), the name holds what it gave.
  pub(super) fn note_held_test(&mut self, name: &str, value: ExprId) {
    // `bool(x)` is true where `x` is.
    let value = match &self.module.exprs[value] {
      Expr::Call { callee, args, keywords }
        if keywords.is_empty()
          && args.len() == 1
          && matches!(&self.module.exprs[*callee], Expr::Name(function)
            if function == "bool" && self.scope.lookup(function).is_none()) =>
      {
        args[0]
      }
      _ => value,
    };
    let mut reads = Vec::new();
    if !self.held_test_reads(value, &mut reads) || reads.iter().any(|read| read == name) {
      return;
    }
    // A name some function binds again by `global` or `nonlocal` may change under it.
    if reads.iter().chain([&name.to_string()]).any(|read| self.module.rebound_by_functions.contains(read)) {
      return;
    }
    self.scope.note_held_test(name, self.current, value, reads);
  }

  /// Whether `test` is one a name can hold what it gave, adding to `reads` the names it reads.
  fn held_test_reads(&self, test: ExprId, reads: &mut Vec<String>) -> bool {
    let module = self.module;
    let literal = |expr: ExprId| {
      matches!(
        module.exprs[expr],
        Expr::None | Expr::Bool(_) | Expr::Int(_) | Expr::Str(_) | Expr::Float(_)
      )
    };
    let builtin = |callee: ExprId, names: &[&str]| {
      matches!(&module.exprs[callee], Expr::Name(function)
        if names.contains(&function.as_str()) && self.scope.lookup(function).is_none())
    };
    match &module.exprs[test] {
      Expr::Name(name) => {
        reads.push(name.clone());
        true
      }
      Expr::Unary { op: UnaryOp::Not, operand } => self.held_test_reads(*operand, reads),
      Expr::BoolOp { lhs, rhs, .. } => self.held_test_reads(*lhs, reads) && self.held_test_reads(*rhs, reads),
      Expr::Compare {
        op: CompareOp::Is | CompareOp::IsNot | CompareOp::Eq | CompareOp::NotEq,
        lhs,
        rhs,
      } => {
        [*lhs, *rhs].into_iter().all(|side| match &module.exprs[side] {
          Expr::Name(name) => {
            reads.push(name.clone());
            true
          }
          _ => literal(side),
        }) && [*lhs, *rhs].iter().any(|side| matches!(module.exprs[*side], Expr::Name(_)))
      }
      Expr::Membership { element, container, .. } => {
        let Expr::Name(name) = &module.exprs[*element] else {
          return false;
        };
        let (Expr::Tuple(items) | Expr::List(items) | Expr::Set(items)) = &module.exprs[*container] else {
          return false;
        };
        reads.push(name.clone());
        items.iter().all(|item| literal(*item))
      }
      Expr::Call { callee, args, keywords }
        if keywords.is_empty() && builtin(*callee, &["isinstance", "hasattr", "callable"]) =>
      {
        let Some(Expr::Name(object)) = args.first().map(|first| &module.exprs[*first]) else {
          return false;
        };
        reads.push(object.clone());
        args[1..].iter().all(|arg| match &module.exprs[*arg] {
          Expr::Name(name) => {
            reads.push(name.clone());
            true
          }
          Expr::Str(_) => true,
          Expr::Tuple(items) => items.iter().all(|item| match &module.exprs[*item] {
            Expr::Name(name) => {
              reads.push(name.clone());
              true
            }
            _ => false,
          }),
          _ => false,
        })
      }
      _ => false,
    }
  }

  /// What `expr` is, when a test of it can narrow it on this path: a variable, or an attribute
  /// an object certainly holds itself and reading which runs nothing (no property, descriptor
  /// or `__getattribute__`), of an object known for certain (not one that stands for several),
  /// read through such a chain (`self.conn`, `self.pool.conn`).
  pub(super) fn narrowable(&self, expr: ExprId) -> Option<(Narrowed, Ty)> {
    match &self.module.exprs[expr] {
      Expr::Name(name) => {
        let ty = self.scope.lookup(name)?.clone();
        Some((Narrowed::Name(name.clone()), ty))
      }
      // `(x := f()) is not None` asks about what `x` now holds (6.12).
      Expr::Named { target, .. } => {
        let ty = self.scope.lookup(target)?.clone();
        Some((Narrowed::Name(target.clone()), ty))
      }
      Expr::Attribute { object, attr } if !super::is_dunder(attr) => {
        let (_, Ty::Ref(holder)) = self.narrowable(*object)? else {
          return None;
        };
        let crate::ty::ObjectKind::Instance(class) = holder.kind else {
          return None;
        };
        // Of an object only declared to be what it is, what it has is on trust too, read plainly
        // or not.
        if !self.scope.heap.once_declared(holder)
          && (self.scope.heap.is_summary(holder)
            || !self.reads_plainly(class)
            || self.write_is_hooked(&Ty::Ref(holder), attr))
        {
          return None;
        }
        let Ty::Instance { attrs, .. } = self.scope.heap.contents(holder) else {
          return None;
        };
        let ty = attrs.get(attr)?.clone();
        // One not set on some path is not narrowed: there, a read finds what the class has.
        if ty.without_absent().is_some() {
          return None;
        }
        Some((Narrowed::Attribute(holder, attr.clone()), ty))
      }
      _ => None,
    }
  }

  /// Whether `type(member)` is `class`, when both are known for certain: a class of the
  /// project, or a builtin class. Not for what is taken on trust from an annotation, which may
  /// be of a subclass.
  fn exact_type_is(&self, member: &Ty, class: &Ty) -> Option<bool> {
    #[derive(PartialEq)]
    enum Exact {
      Project(usize),
      Builtin(String),
      /// A class of the standard library other than a builtin, by its stub's name.
      Stub(String),
    }
    if self.scope.heap.is_declared(member) {
      return None;
    }
    let builtin = |name: &str| Some(Exact::Builtin(name.to_string()));
    let of_member = match self.load(member) {
      // A dict of a class built on `dict`: that class.
      Ty::Dict { .. } if let Some(class) = self.dict_class(member) => match class? {
        Ty::Stub(stub) => Some(Exact::Stub(stub.name.to_string())),
        _ => return None,
      },
      Ty::Str(_) | Ty::StrAround(_) => builtin("str"),
      Ty::Int(_) => builtin("int"),
      Ty::Float(_) => builtin("float"),
      // A comparison may give anything (`__eq__`); `True` and `False` written out are `bool`s.
      Ty::Bool(Some(_)) => builtin("bool"),
      Ty::List(..) => builtin("list"),
      Ty::Dict { .. } => builtin("dict"),
      Ty::Set(kind, ..) => builtin(kind.name()),
      Ty::Tuple(_) | Ty::TupleOf(_) => builtin("tuple"),
      Ty::Range(_) => builtin("range"),
      Ty::None => builtin("NoneType"),
      _ => self.class_of(member).map(Exact::Project),
    }?;
    let of_class = match class {
      Ty::Class { id, .. } => Exact::Project(*id),
      Ty::Stub(stub) => match stub.name.strip_prefix("builtins.") {
        Some(own) => Exact::Builtin(own.to_string()),
        None => Exact::Stub(stub.name.to_string()),
      },
      _ => return None,
    };
    Some(of_member == of_class)
  }

  /// What `target` is now, on this path.
  fn narrowed_now(&self, target: &Narrowed) -> Option<Ty> {
    match target {
      Narrowed::Name(name) => self.scope.lookup(name).cloned(),
      Narrowed::Attribute(holder, attr) => match self.scope.heap.contents(*holder) {
        Ty::Instance { attrs, .. } => attrs.get(attr).cloned(),
        _ => None,
      },
    }
  }

  /// Records what `target` is on this path.
  fn set_narrowed(&mut self, target: &Narrowed, ty: Ty) {
    match target {
      Narrowed::Name(name) => {
        // What a pattern reads from an attribute: found of the attribute too, if it holds that still.
        if let Some(read) = self.module.read_as.get(name)
          && let Some((attribute @ Narrowed::Attribute(..), held)) = self.narrowable(*read)
          && self.scope.lookup(name) == Some(&held)
        {
          self.set_narrowed(&attribute, ty.clone());
        }
        self.scope.narrow(name, ty);
      }
      Narrowed::Attribute(holder, attr) => {
        if let Ty::Instance {
          class,
          name,
          mut attrs,
          partial,
        } = self.scope.heap.contents(*holder)
        {
          // One only declared to be what it is: what runs from here may change it unseen, and it
          // may stand for several. That it is `None` is not kept.
          let once_declared = self.scope.heap.once_declared(*holder);
          let ty = match once_declared && *ty.undeclared().0 == Ty::None {
            true => Ty::External,
            false => ty,
          };
          attrs.insert(attr.clone(), ty);
          let contents = Ty::Instance {
            class,
            name,
            attrs,
            partial,
          };
          match once_declared {
            true => self.scope.heap.say_declared(*holder, contents),
            false => self.scope.heap.store(*holder, contents),
          }
        }
      }
    }
  }

  /// On the path where what `target` is equals one of `values` (literals), or equals none of
  /// them: the literals it may be that cannot, or certainly do, are not what it is. What is not
  /// a literal may define `__eq__` as it likes, and is kept.
  fn narrow_equal(&mut self, (target, _): &(Narrowed, Ty), values: &[Ty], equal: bool) {
    let target = target.clone();
    self.narrow_members_at(&target, |_, member| {
      let member = member.undeclared().0;
      let Some(member) = literal_key(member) else {
        // `None` equals nothing but itself.
        return *member != Ty::None || values.contains(&Ty::None) == equal;
      };
      let matches = values.iter().any(|value| literal_key(value) == Some(member.clone()));
      matches == equal
    });
  }

  pub(super) fn narrow_none(&mut self, name: &str, is_none: bool) {
    let Some(ty) = self.scope.lookup(name).cloned() else {
      return;
    };
    self.narrow_none_at(&(Narrowed::Name(name.to_string()), ty), is_none);
  }

  fn narrow_none_at(&mut self, (target, ty): &(Narrowed, Ty), is_none: bool) {
    let narrowed = match ty {
      // An unconstrained parameter narrowed to `None` records that this path accepts `None`.
      Ty::External if is_none => Ty::None,
      Ty::External => {
        if let Narrowed::Name(name) = target
          && !self.scope.is_open_param(name)
        {
          self.scope.note_not_none(name);
        }
        return;
      }
      Ty::Union(members) if is_none && members.iter().any(|m| *m.undeclared().0 == Ty::None) => {
        Ty::None
      }
      Ty::Union(members) if !is_none => Ty::union(
        members
          .iter()
          .filter(|m| *m.undeclared().0 != Ty::None)
          .cloned(),
      ),
      // Not what its annotation says.
      ty if is_none && self.scope.heap.is_declared(ty) => {
        if let Narrowed::Name(name) = target {
          self.scope.note_contrary(name, ty.clone());
        }
        Ty::None
      }
      // Anything else is already as narrow as the test can make it, or contradicts the test
      // (the path is unreachable).
      _ => return,
    };
    self.set_narrowed(target, narrowed);
  }

  /// Where `callable(name)` is true: what `name` is declared to be, if its class is not callable,
  /// is an object of a subclass that defines `__call__` (3.3.6), so not what the annotation
  /// names; and not `None`, whose class has no subclasses.
  fn narrow_declared_callable(&mut self, name: &str) {
    let Some(held) = self.scope.lookup(name).cloned() else {
      return;
    };
    let members: Vec<Ty> = match &held {
      Ty::Union(members) => members.iter().cloned().collect(),
      other => vec![other.clone()],
    };
    if !members.iter().any(|member| matches!(member, Ty::Declared(_))) {
      return;
    }
    let kept: Vec<Ty> = members
      .into_iter()
      .filter_map(|member| match &member {
        Ty::Declared(inner) if **inner == Ty::None => None,
        Ty::Declared(inner)
          if !matches!(**inner, Ty::Callable { .. })
            && self.has_attribute(inner, crate::ty::CALL) != Some(true) =>
        {
          Some(Ty::External)
        }
        _ => Some(member),
      })
      .collect();
    if !kept.is_empty() {
      self.scope.narrow(name, Ty::union(kept));
    }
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
        && (attr != crate::ty::CALL || this.is_callable(member) != Some(!truth))
    });
    // A class that lacks it as it is defined and as it is known to have been changed has it on
    // this path only if code not seen gave it (something in the project assigns the name on
    // objects other than `self`): what else that code did is not known either.
    if truth
      && let Some(held) = self.scope.lookup(name).cloned()
    {
      let unseen = |this: &Self, member: &Ty| {
        matches!(member, Ty::Class { id, .. } if this.class_lacks_as_defined(*id, attr))
      };
      let changed = match &held {
        Ty::Union(members) if members.iter().any(|member| unseen(self, member)) => Ty::union(
          members
            .iter()
            .map(|member| match unseen(self, member) {
              true => Ty::External,
              false => member.clone(),
            }),
        ),
        member if unseen(self, member) => Ty::External,
        _ => return,
      };
      self.scope.narrow(name, changed);
    }
  }

  /// What the class written as `expr` in `isinstance(x, expr)` is, read without running anything:
  /// a name, a module's attribute (`ast.Name`), or a tuple of those. `None` for what is not
  /// read so, or is not known.
  pub(super) fn peek_class(&self, expr: ExprId) -> Option<Ty> {
    let module = self.module;
    match &module.exprs[expr] {
      Expr::Name(_) => self.peek_name(expr),
      Expr::Attribute { object, attr } => match &module.exprs[*object] {
        Expr::Name(object) => match self.scope.lookup(object).cloned() {
          Some(module @ Ty::Module(_)) => self.lookup_attribute(&module, attr),
          _ => None,
        },
        _ => None,
      },
      // Each, or `Unknown` for one not known: `instance_of` decides by what it can.
      Expr::Tuple(items) => Some(Ty::Tuple(
        items
          .iter()
          .map(|item| self.peek_class(*item).unwrap_or(Ty::External))
          .collect(),
      )),
      _ => None,
    }
  }

  /// On the path where `isinstance(target, class)` is `truth`: what that found of the object
  /// `target` holds, kept with the name (see `Scope::note_class_test`). Where it is true, the
  /// object is one of the class (of one of the classes, for a tuple, which says not which);
  /// where false, of none of them. A class whose metaclass answers with `__instancecheck__`
  /// may answer otherwise the next time, and an object whose `__class__` is assigned may be of
  /// another class by then: what it answers then is not kept.
  fn note_class_test(&mut self, target: &Narrowed, class: Option<&Ty>, truth: bool) {
    let Narrowed::Name(name) = target else {
      return;
    };
    if self.assigned.class_reassigned {
      return;
    }
    let classes: Vec<usize> = match class {
      Some(Ty::Class { id, .. }) => vec![*id],
      Some(Ty::Tuple(items)) if !truth => items
        .iter()
        .filter_map(|item| match item {
          Ty::Class { id, .. } => Some(*id),
          _ => None,
        })
        .collect(),
      _ => return,
    };
    for class in classes {
      if self.answers_by_hook(class) {
        continue;
      }
      self.scope.note_class_test(name, class, truth);
    }
  }

  /// The class `class_expr` names in a test, where it is not one of the project's, or not yet.
  fn tested_class(&self, class_expr: ExprId) -> Option<TestedClass> {
    match self.peek_value(class_expr).or_else(|| self.peek_class(class_expr)) {
      Some(Ty::Stub(stub)) => Some(TestedClass::Library(stub)),
      Some(_) => None,
      None => match &self.module.exprs[class_expr] {
        Expr::Name(name)
          if self.module.bound_names.contains(name)
            && !self.module.rebound_names.contains(name)
            && !self.module.rebound_by_functions.contains(name) =>
        {
          Some(TestedClass::Later(name.clone()))
        }
        _ => None,
      },
    }
  }

  /// Whether `isinstance` with the project's class `class` may answer otherwise for the same
  /// object: its metaclass decides with `__instancecheck__` (3.3.4), or objects of classes not
  /// its subclasses are taken for its own.
  fn answers_by_hook(&self, class: usize) -> bool {
    self.metaclass_hook(class, "__instancecheck__").is_some() || self.classes[class].checks_instances
  }

  /// What `isinstance(name, class)` answers, by what tests on this path found of the object
  /// `name` holds: an object of a class is one of each class that class inherits from, and an
  /// object of none of a class's objects is of none of its subclasses'. `None` where they do not
  /// settle it.
  pub(super) fn instance_of_by_tests(&self, name: &str, class: &Ty) -> Option<bool> {
    let found = self.scope.class_tests(name);
    if found.is_empty() || self.assigned.class_reassigned {
      return None;
    }
    match class {
      Ty::Class { id, .. } => {
        let tested = *id;
        if self.answers_by_hook(tested) {
          return None;
        }
        found.iter().find_map(|&(of, truth)| {
          let related = match truth {
            true => of == tested || self.is_subclass(of, tested) == Some(true),
            false => of == tested || self.is_subclass(tested, of) == Some(true),
          };
          related.then_some(truth)
        })
      }
      Ty::Tuple(items) => {
        let answers: Vec<Option<bool>> = items
          .iter()
          .map(|item| self.instance_of_by_tests(name, item))
          .collect();
        if answers.contains(&Some(true)) {
          Some(true)
        } else if answers.iter().all(|answer| *answer == Some(false)) {
          Some(false)
        } else {
          None
        }
      }
      _ => None,
    }
  }

  fn narrow_isinstance(
    &mut self,
    target: &Narrowed,
    class_expr: ExprId,
    class: Option<Ty>,
    truth: bool,
  ) {
    self.note_class_test(target, class.as_ref(), truth);
    if truth
      && let Narrowed::Name(name) = target
      && let Some(tested) = self.tested_class(class_expr)
    {
      self.scope.note_stub_test(name, tested);
    }
    if let Narrowed::Name(name) = target
      && self.scope.is_open_param(name)
    {
      if truth {
        // The path has established the parameter's type nominally; what it reads from it is
        // not a structural requirement on callers.
        self.scope.guard(name, None);
      }
      return;
    }
    if truth {
      self.narrow_stub_objects(target, class.as_ref());
    }
    // Each of what it may be that `isinstance` is known to answer the other way for is not
    // what it is on this path: a class of the project, a builtin class written by name, a
    // stub class, or a tuple of those. One taken on trust from an annotation may be of a
    // subclass.
    let class = class.unwrap_or(Ty::External);
    self.narrow_declared(target, class_expr, &class, truth);
    self.narrow_members_at(target, |this, member| {
      if this.scope.heap.is_declared(member) {
        return true;
      }
      match this.instance_of(member, class_expr, &class) {
        Some(is_instance) => is_instance == truth,
        // It may or may not be an instance of the tested class.
        None => true,
      }
    });
  }

  /// On the path where `isinstance(target, class)` is `truth`: what `target` may be of what an
  /// annotation says it is. An object said to be of a class may be of a subclass, so one that is
  /// also of `class`, which inherits from that, is of `class`. Where nothing the annotation says
  /// can be, the code is there for a value that is not what it says: nothing is known of it.
  fn narrow_declared(&mut self, target: &Narrowed, class_expr: ExprId, class: &Ty, truth: bool) {
    let Some(ty) = self.narrowed_now(target) else {
      return;
    };
    let members = match ty.clone() {
      Ty::Union(members) => members.into_vec(),
      one => vec![one],
    };
    let mut kept = Vec::new();
    // Whether anything it may be passes.
    let mut passes = false;
    let mut declared = false;
    for member in members {
      if !self.scope.heap.is_declared(&member) {
        passes |= self.instance_of(&member, class_expr, class) != Some(!truth);
        kept.push(member);
        continue;
      }
      declared = true;
      let before = kept.len();
      let is = self.instance_of(member.undeclared().0, class_expr, class);
      if is == Some(!truth) || (truth && is.is_none()) {
        let within = match truth {
          true => self.tested_within(&member, class_expr, class),
          false => Vec::new(),
        };
        if within.is_empty() && is.is_none() {
          // Also of a class that is not known: it may have more than it is declared to.
          kept.push(match member.undeclared().0 {
            Ty::StubInstance(..) => member,
            _ => Ty::External.declared(),
          });
        }
        for ty in within {
          kept.push(self.declared_value(&ty));
        }
      } else {
        kept.push(member);
      }
      passes |= kept.len() > before;
    }
    if !declared {
      return;
    }
    let narrowed = match passes {
      true => Ty::union(kept),
      false => Ty::External.declared(),
    };
    if narrowed != ty {
      self.set_narrowed(target, narrowed);
    }
  }

  /// Objects of each class `isinstance` is asked of (`class`, or those in it) that inherits from
  /// the class `member` is declared to be of.
  fn tested_within(&self, member: &Ty, class_expr: ExprId, class: &Ty) -> Vec<Ty> {
    if let Ty::Tuple(classes) = class {
      let items = match &self.module.exprs[class_expr] {
        Expr::Tuple(items) if items.len() == classes.len() => items.clone(),
        _ => vec![class_expr; classes.len()],
      };
      return items
        .into_iter()
        .zip(classes)
        .flat_map(|(item, class)| self.tested_within(member, item, class))
        .collect();
    }
    match (self.load(member.undeclared().0), class) {
      (Ty::Instance { class: of, .. }, Ty::Class { id, name })
        if self.is_instance_of(*id, of) == Some(true) =>
      {
        vec![Ty::Instance {
          class: *id,
          name: name.clone(),
          attrs: indexmap::IndexMap::default().into(),
          partial: true,
        }]
      }
      // `bool` inherits from `int`.
      (Ty::Int(None), Ty::External)
        if matches!(&self.module.exprs[class_expr], Expr::Name(name)
          if name == "bool" && self.scope.lookup(name).is_none()) =>
      {
        vec![Ty::Bool(None)]
      }
      _ => Vec::new(),
    }
  }

  /// On the path where `issubclass(name, class)` is `truth`: the classes `name` may be that
  /// do, or do not, inherit from it.
  /// An `except` clause naming `classes` (a class, or a tuple of them) is checked against
  /// what was raised: the `__subclasscheck__` of each one's metaclass of the project is called
  /// with the class and that exception's class, not known here.
  fn subclass_checks_run(&mut self, classes: &Ty) {
    let classes = match classes {
      Ty::Tuple(items) => items.clone(),
      other => vec![other.clone()],
    };
    for class in classes {
      if let Ty::Class { id, .. } = &class
        && let Some(hook) = self.metaclass_hook(*id, "__subclasscheck__")
        && self.call_value(hook, vec![class.clone(), Ty::External]).is_none()
      {
        self.run_unseen(hook);
      }
    }
  }

  fn narrow_issubclass(&mut self, target: &Narrowed, class: Option<Ty>, truth: bool) {
    let Some(Ty::Class { id, .. }) = class else {
      return;
    };
    // Its metaclass's `__subclasscheck__` decides (3.3.4).
    if self.metaclass_hook(id, "__subclasscheck__").is_some() {
      return;
    }
    self.narrow_members_at(target, |this, member| match member {
      Ty::Class { id: member, .. } => match this.is_instance_of(*member, id) {
        Some(inherits) => inherits == truth,
        None => true,
      },
      _ => true,
    });
  }

  /// On the path where `isinstance(name, class)` holds: an object of a stub class `name`
  /// may be is of `class`, when that is a stub class that inherits from it, and otherwise of
  /// something not known (a subclass of the project, one inheriting from both).
  fn narrow_stub_objects(&mut self, target: &Narrowed, class: Option<&Ty>) {
    let Some(ty) = self.narrowed_now(target) else {
      return;
    };
    let narrow = |member: &Ty| -> Ty {
      let (inner, declared) = member.undeclared();
      let Ty::StubInstance(stub, _) = inner else {
        return member.clone();
      };
      let narrowed = match class {
        Some(Ty::Stub(tested)) if tested == stub => inner.clone(),
        Some(Ty::Stub(tested))
          if self.stdlib.makes_instances_of(tested.id)
            && self.stdlib.inherits(tested.id, stub.id) =>
        {
          Ty::StubInstance(tested.clone(), Vec::new())
        }
        _ => Ty::External,
      };
      if declared {
        narrowed.declared()
      } else {
        narrowed
      }
    };
    let narrowed = match &ty {
      Ty::Union(members) => Ty::union(members.iter().map(narrow)),
      other => narrow(other),
    };
    if narrowed != ty {
      self.set_narrowed(target, narrowed);
    }
  }

  /// Keeps the members of union-typed `name` that `keep` allows on this path.
  fn narrow_members(&mut self, name: &str, keep: impl Fn(&Self, &Ty) -> bool) {
    self.narrow_members_at(&Narrowed::Name(name.to_string()), keep);
  }

  /// Puts what `change` makes of each member of what `target` is in its place, on this path.
  fn map_members_at(&mut self, target: &Narrowed, change: impl Fn(&Ty) -> Ty) {
    let Some(now) = self.narrowed_now(target) else {
      return;
    };
    let changed = match &now {
      Ty::Union(members) => Ty::union(members.iter().map(&change).collect::<Vec<_>>()),
      one => change(one),
    };
    if changed != now {
      self.set_narrowed(target, changed);
    }
  }

  /// Keeps the members of what union-typed `target` is that `keep` allows on this path.
  pub(super) fn narrow_members_at(&mut self, target: &Narrowed, keep: impl Fn(&Self, &Ty) -> bool) {
    let Some(Ty::Union(members)) = self.narrowed_now(target) else {
      return;
    };
    let kept: Vec<Ty> = members
      .iter()
      .filter(|member| keep(self, member))
      .cloned()
      .collect();
    if !kept.is_empty() {
      self.set_narrowed(target, Ty::union(kept));
    }
  }
}

/// The variables `test` asks whether they are `None`, itself or in an `and`, `or` or `not`.
fn asked_none<'a>(module: &'a hir::Module, test: ExprId, names: &mut Vec<&'a str>) {
  match &module.exprs[test] {
    Expr::BoolOp { lhs, rhs, .. } => {
      asked_none(module, *lhs, names);
      asked_none(module, *rhs, names);
    }
    Expr::Unary {
      op: UnaryOp::Not,
      operand,
    } => asked_none(module, *operand, names),
    Expr::Compare {
      op: CompareOp::Is | CompareOp::IsNot,
      lhs,
      rhs,
    } if matches!(module.exprs[*rhs], Expr::None) => {
      if let Expr::Name(name) = &module.exprs[*lhs] {
        names.push(name);
      }
    }
    _ => {}
  }
}

/// Whether one of `stmts` itself assigns to variable `name`.
fn binds(stmts: &[Stmt], name: &str) -> bool {
  stmts
    .iter()
    .any(|stmt| matches!(stmt, Stmt::Assign { target: AssignTarget::Name(target), .. } if target == name))
}

/// Whether two expressions are written the same, for the forms a value is read through.
fn same_expr(exprs: &la_arena::Arena<Expr>, a: ExprId, b: ExprId) -> bool {
  let same = |a: &ExprId, b: &ExprId| same_expr(exprs, *a, *b);
  match (&exprs[a], &exprs[b]) {
    (Expr::Name(a), Expr::Name(b)) | (Expr::Str(a), Expr::Str(b)) => a == b,
    (Expr::Int(a), Expr::Int(b)) => a == b,
    (Expr::Bool(a), Expr::Bool(b)) => a == b,
    (Expr::None, Expr::None) => true,
    (Expr::Attribute { object, attr }, Expr::Attribute { object: other, attr: name }) => {
      attr == name && same(object, other)
    }
    (Expr::Subscript { object, index }, Expr::Subscript { object: other, index: at }) => {
      same(object, other) && same(index, at)
    }
    (
      Expr::Call { callee, args, keywords },
      Expr::Call { callee: other, args: given, keywords: named },
    ) => {
      keywords.is_empty()
        && named.is_empty()
        && args.len() == given.len()
        && same(callee, other)
        && args.iter().zip(given).all(|(a, b)| same(a, b))
    }
    _ => false,
  }
}

/// What a test narrows.
#[derive(Clone)]
pub(super) enum Narrowed {
  Name(String),
  /// What an object holds under a name.
  Attribute(crate::ty::ObjectRef, String),
}

/// An argument written out, as a method of `str` is given it.
fn literal_piece(expr: &Expr) -> Option<Option<super::strings::Piece>> {
  use super::strings::Piece;
  Some(Some(match expr {
    Expr::Str(value) => Piece::Str(value.clone()),
    Expr::Int(value) => Piece::Int(*value),
    Expr::Bool(value) => Piece::Bool(*value),
    Expr::None => Piece::None,
    _ => return None,
  }))
}

/// The value a literal `==` compares with.
fn literal_ty(expr: &Expr) -> Option<Ty> {
  Some(match expr {
    Expr::Str(value) => Ty::Str(Some(value.clone().into())),
    Expr::Int(value) => Ty::Int(Some(*value)),
    Expr::Bool(value) => Ty::Bool(Some(*value)),
    Expr::None => Ty::None,
    _ => return None,
  })
}

/// A known string, integer or `bool` as `==` sees it: `True == 1`.
#[derive(Clone, PartialEq)]
enum LiteralKey {
  Str(crate::ty::RcStr),
  Int(i64),
}

fn literal_key(ty: &Ty) -> Option<LiteralKey> {
  match ty {
    Ty::Str(Some(value)) => Some(LiteralKey::Str(value.clone())),
    Ty::Int(Some(value)) => Some(LiteralKey::Int(*value)),
    Ty::Bool(Some(value)) => Some(LiteralKey::Int(i64::from(*value))),
    _ => None,
  }
}

/// How the state past a loop is made up.
#[derive(Clone, Copy)]
struct LoopExit {
  /// The loop has an `else`: the state past it is that of the paths that leave it without
  /// `break`, and `Loops::last_breaks` holds those that break out.
  breaks_apart: bool,
  /// The body runs at least once: the state before the loop is not one past it.
  at_least_once: bool,
}

/// Whether a `raise` is written in `body`, not counting the functions and classes in it.
fn raises(body: &[Stmt]) -> bool {
  body.iter().any(|stmt| match stmt {
    Stmt::Raise { .. } | Stmt::Unsupported { .. } => true,
    Stmt::If { body, orelse, .. } | Stmt::For { body, orelse, .. } | Stmt::While { body, orelse, .. } => {
      raises(body) || raises(orelse)
    }
    Stmt::With { body, .. } => raises(body),
    Stmt::Match { cases, .. } => cases.iter().any(|case| raises(&case.body)),
    Stmt::Try { body, handlers, orelse, finalbody, .. } => {
      raises(body) || raises(orelse) || raises(finalbody) || handlers.iter().any(|handler| raises(&handler.body))
    }
    _ => false,
  })
}

/// Whether a loop body may leave the loop before it has gone through every element: by
/// `return`, or a `break` of its own.
fn leaves_early(body: &[Stmt]) -> bool {
  fn leaves(stmt: &Stmt, own_loop: bool) -> bool {
    let any = |body: &[Stmt]| body.iter().any(|stmt| leaves(stmt, own_loop));
    match stmt {
      Stmt::Return { .. } => true,
      Stmt::Break => own_loop,
      Stmt::Unsupported { returns, .. } => *returns,
      Stmt::If { body, orelse, .. } => any(body) || any(orelse),
      Stmt::With { body, .. } => any(body),
      Stmt::Match { cases, .. } => cases.iter().any(|case| any(&case.body)),
      Stmt::Try {
        body,
        handlers,
        orelse,
        finalbody,
        ..
      } => {
        any(body)
          || handlers.iter().any(|handler| any(&handler.body))
          || any(orelse)
          || any(finalbody)
      }
      // A `break` in a loop inside it leaves that loop; one in that loop's `else` leaves
      // this one.
      Stmt::For { body, orelse, .. } | Stmt::While { body, orelse, .. } => {
        body.iter().any(|stmt| leaves(stmt, false)) || any(orelse)
      }
      _ => false,
    }
  }
  body.iter().any(|stmt| leaves(stmt, true))
}

/// Whether `def`, in `module`, is a generator decorated with `contextmanager` that wraps a
/// `yield` in a `try` with handlers: what the `with` body raises may be caught there.
fn catching_context_manager(module: &hir::Module, def: &hir::FunctionDef) -> bool {
  let decorated = def.decorators.iter().any(|call| {
    let Expr::Call { callee, .. } = &module.exprs[*call] else {
      return false;
    };
    match &module.exprs[*callee] {
      Expr::Name(name) => name == "contextmanager",
      Expr::Attribute { attr, .. } => attr == "contextmanager",
      _ => false,
    }
  });
  decorated
    && def.is_generator
    && def
      .body
      .iter()
      .any(|stmt| matches!(stmt, Stmt::Try { handlers, .. } if !handlers.is_empty()))
}

/// Where `any` or `all` stops going through a generator: `when` an item is that truthy.
#[derive(Default)]
struct Stop {
  when: Option<bool>,
  /// An item certainly there decided: nothing after it runs.
  stopped: bool,
  /// The states after each item that may have decided.
  may_have: Vec<crate::scope::Scope>,
}

/// Whether all `ty` may be is taken from annotations.
fn wholly_declared(ty: &Ty) -> bool {
  match ty {
    Ty::Declared(_) => true,
    Ty::Union(members) => members.iter().all(wholly_declared),
    _ => false,
  }
}
