//! `match` (8.6): the cases tried in order, each on the paths no earlier one took.

use diagnostics::Rule;
use hir::{ExprId, MatchCase, MatchStep, Shape};

use super::flow::Narrowed;
use super::{Flow, TyCheck};
use crate::scope::{Cause, Scope};
use crate::ty::Ty;

/// The paths a pattern has not matched on, so far.
type Failed = Vec<Scope>;

impl<'m> TyCheck<'m> {
  pub(super) fn infer_match(&mut self, subject: ExprId, held: Option<&str>, cases: &'m [MatchCase]) -> Flow {
    let ty = self.infer_expr(subject);
    if self.raised() {
      return Flow::Exit;
    }
    if let Some(held) = held {
      self.bind(held, ty);
    }
    // The paths that go on after the statement.
    let mut ends: Vec<Scope> = Vec::new();
    // An earlier case may have been taken: this one is not reached for certain.
    let mut perhaps = false;
    let mut left = true;
    for case in cases {
      let mut failed = Failed::new();
      let matched = self.in_condition_if(perhaps, |this| {
        let matched = this.match_steps(&case.steps, &mut failed);
        if matched {
          let certain = failed.is_empty();
          let flow = this.in_condition_if(!certain, |this| this.infer_block(&case.body));
          if flow == Flow::Next {
            // As for the branch of an `if` known to be taken.
            if certain && this.last_call.unfollowed && matches!(case.body.last(), Some(hir::Stmt::Expr(_))) {
              this.scope.note_unfollowed_end();
            }
            ends.push(this.scope.clone());
          }
        }
        matched
      });
      perhaps |= matched;
      left = self.go_on_from(failed);
      if !left {
        break;
      }
    }
    if left {
      ends.push(self.scope.clone());
    }
    match self.go_on_from(ends) {
      true => Flow::Next,
      false => Flow::Exit,
    }
  }

  /// Goes on from where any of `paths` is; false if there are none.
  fn go_on_from(&mut self, paths: Vec<Scope>) -> bool {
    let mut paths = paths.into_iter();
    let Some(first) = paths.next() else {
      return false;
    };
    self.scope = first;
    for path in paths {
      self.scope.merge_as(path, Cause::Ordinary(self.depth()));
    }
    self.scope.leave_conditions(self.depth());
    true
  }

  /// Takes `steps` from here: whether the pattern may match, the state then being the one in which it
  /// did. Those in which it did not are added to `failed`.
  fn match_steps(&mut self, steps: &'m [MatchStep], failed: &mut Failed) -> bool {
    steps
      .iter()
      .all(|step| self.in_condition_if(!failed.is_empty(), |this| this.match_step(step, failed)))
  }

  fn match_step(&mut self, step: &'m MatchStep, failed: &mut Failed) -> bool {
    match step {
      MatchStep::Do(stmt) => self.infer_stmt(stmt) == Flow::Next,
      MatchStep::Test(test) => {
        // What raises in it ends this path, as it would a statement's.
        let began = Some((self.depth(), self.scope.current_frame().activation));
        let outer_began = std::mem::replace(&mut self.raising.statement_began, began);
        let ty = self.read_only(*test);
        let truth = self.truth_of(*test, &ty);
        self.raising.statement_began = outer_began;
        if self.raised() {
          return false;
        }
        if truth != Some(true) {
          let before = self.scope.clone();
          if truth.is_none() {
            self.narrow(*test, false);
          }
          failed.push(std::mem::replace(&mut self.scope, before));
        }
        if truth.is_none() {
          self.narrow(*test, true);
        }
        truth != Some(false)
      }
      MatchStep::OneOf(alternatives) => {
        let mut matched = Vec::new();
        for (at, steps) in alternatives.iter().enumerate() {
          let mut not_this = Failed::new();
          if self.in_condition_if(at > 0, |this| this.match_steps(steps, &mut not_this)) {
            matched.push(self.scope.clone());
          }
          if !self.go_on_from(not_this) {
            return self.go_on_from(matched);
          }
        }
        failed.push(self.scope.clone());
        self.go_on_from(matched)
      }
    }
  }

  /// Whether what `subject` is has the shape a sequence or mapping pattern asks for.
  pub(super) fn infer_has_shape(&mut self, id: ExprId, subject: ExprId, shape: Shape) -> Ty {
    let ty = self.infer_expr(subject);
    let known = match self.scope.heap.is_declared(&ty) {
      true => None,
      false => self.has_shape(&ty, id, shape),
    };
    if let Shape::Sequence { .. } = shape
      && known != Some(false)
    {
      self.used_through(&ty, &["__len__"]);
    }
    Ty::Bool(known)
  }

  /// Whether `ty` is a sequence of as many items as asked, or a mapping (8.6.4.8, 8.6.4.9): an
  /// instance of `collections.abc.Sequence` or `Mapping`, and no string.
  fn has_shape(&self, ty: &Ty, at: ExprId, shape: Shape) -> Option<bool> {
    if let Ty::Union(members) = ty {
      let mut each = members.iter().map(|member| match self.scope.heap.is_declared(member) {
        true => None,
        false => self.has_shape(member, at, shape),
      });
      let first = each.next()??;
      return each.all(|other| other == Some(first)).then_some(first);
    }
    let held = self.load(ty);
    if matches!(
      held,
      Ty::Iterator(_) | Ty::View(..) | Ty::Class { .. } | Ty::Module(_) | Ty::Function { .. } | Ty::BoundMethod { .. }
    ) && !matches!(ty, Ty::Class { id, .. } if self.classes[*id].metaclass.is_some() || self.is_opaque(*id))
    {
      return Some(false);
    }
    // One of a class of the project's that inherits from nothing else, and which nothing can have
    // registered with either, is neither.
    if self.class_of(ty).is_some_and(|class| self.stays_the_projects(class)) {
      return Some(false);
    }
    let instance = |module: &str, name: &str| -> Option<bool> {
      let class = self.stdlib.value(self.stdlib.class_named(module, name)?);
      self.instance_of(ty, at, &class)
    };
    let Shape::Sequence { items, or_more } = shape else {
      return instance("typing", "Mapping");
    };
    let string = ["str", "bytes", "bytearray"].map(|name| instance("builtins", name));
    if string.contains(&Some(true)) {
      return Some(false);
    }
    let sequence = match &held {
      Ty::Range(_) => Some(true),
      _ => instance("typing", "Sequence"),
    };
    let length = match &held {
      Ty::Tuple(held) => Some(held.len()),
      Ty::Range(held) => Some(held.len()),
      Ty::List(_, Some(held)) => Some(held.len()),
      _ => None,
    };
    let fits = length.map(|length| length == items || (or_more && length > items));
    match (sequence, fits) {
      (Some(false), _) | (_, Some(false)) => Some(false),
      (Some(true), _) if or_more && items == 0 => Some(true),
      (Some(true), Some(true)) => Some(true),
      _ => None,
    }
  }

  /// Whether `class` and all it inherits from are the project's, and none was handed to code that is
  /// not followed: `Sequence.register(C)`, or a decorator.
  fn stays_the_projects(&self, class: usize) -> bool {
    !self.is_opaque(class)
      && self.classes[class].metaclass.is_none()
      && self.classes[class].mro.iter().all(|base| {
        let base = &self.classes[*base];
        !base.outside && !base.replaced && !base.set_by_name && (!base.decorated || base.dataclass)
      })
  }

  /// On the path where whether `subject` has the shape is `truth`.
  pub(super) fn narrow_by_shape(&mut self, at: ExprId, subject: ExprId, shape: Shape, truth: bool) {
    let Some((target, _)) = self.narrowable(subject) else {
      return;
    };
    if let Narrowed::Name(name) = &target
      && self.scope.is_open_param(name)
    {
      // What the path goes on to read is not asked of callers.
      if truth {
        self.scope.guard(name, None);
      }
      return;
    }
    self.narrow_members_at(&target, |this, member| {
      this.scope.heap.is_declared(member) || this.has_shape(member, at, shape) != Some(!truth)
    });
  }

  /// The name `class.__match_args__` holds at `index`, where `given` are asked for (8.6.4.10).
  pub(super) fn infer_match_arg(&mut self, id: ExprId, class: ExprId, index: usize, given: usize) -> Ty {
    let Ty::Class { id: asked, name } = self.infer_expr(class) else {
      return Ty::External;
    };
    self.note_consulted(&[asked]);
    let held = match self.class_attribute(asked, "__match_args__") {
      Some(Ty::Tuple(names)) => names.clone(),
      Some(_) => return Ty::External,
      // Of a class built on one of the standard library's, that one may have it, or be a builtin
      // whose objects one position takes whole; so may what is not known.
      None if !self.stays_the_projects(asked) => return Ty::External,
      None => Vec::new(),
    };
    if held.len() < given {
      // Python counts before it reads any.
      self.error(
        Rule::Arity,
        format!("`{name}()` accepts {} positional sub-patterns ({given} given)", held.len()),
        self.module.span(id),
      );
      return Ty::Error;
    }
    match &held[index] {
      name @ Ty::Str(_) => name.clone(),
      _ => Ty::External,
    }
  }
}
