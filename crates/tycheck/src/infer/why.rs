//! Why what `reveal_type` shows is not known, when the run explains that (`duckproof check
//! --why`): for each object in it that was given up on, where, why, and through which calls.

use std::rc::Rc;

use diagnostics::Diagnostic;

use super::TyCheck;
use crate::ty::{ObjectKind, ObjectRef, Ty};
use diagnostics::TextRange;
use hir::{Expr, ExprId};

/// How many causes one `reveal_type` explains: the objects nearest the value first.
const MAX_CAUSES: usize = 3;

/// How many of the calls that led to where an object was given up on are shown, nearest first.
const MAX_CALLS: usize = 4;

/// How many objects given up on before, that one was given up on for in turn, are shown.
const MAX_BEFORE: usize = 3;

impl TyCheck<'_> {
  /// `revealed`, the report of what `ty` is, with why each object in it that was given up on
  /// was: a label where it happened, saying what did it, and one at each call that led there.
  pub(super) fn explain_given_up(&self, mut revealed: Diagnostic, ty: &Ty) -> Diagnostic {
    // The value's own objects first, then what they hold.
    let mut objects: Vec<ObjectRef> = Vec::new();
    ty.objects(&mut objects);
    for object in self.scope.heap.reachable(ty) {
      if !objects.contains(&object) {
        objects.push(object);
      }
    }
    // Said to be a value only where nothing has explained it already (a class read).
    let explained = !revealed.labels.is_empty() || !revealed.notes.is_empty();
    if objects.is_empty() && !explained && self.show(ty).to_string().contains("Unknown") {
      // Everything known given up on at once, on this path: what the variables held usually
      // was too, which may be where the value went.
      if let Some(why) = self.scope.heap.all_dropped_why()
        && let Some(&(module, span)) = why.at.last()
      {
        let file = (module != self.current).then(|| self.index.paths[module].clone());
        let said = format!(
          "why: what every variable held may have been forgotten here, with every object: {}",
          reasons_of(&why)
        );
        revealed = revealed.with_label_in(file, span, said);
        revealed = self.with_calls(revealed, &why);
        return revealed.with_note(
          "why: what is `Unknown` here is a value, not an object that was given up on: it came \
           from code that is not followed, from something that gives no known value, or from \
           a variable forgotten where marked",
        );
      }
      return revealed.with_note(
        "why: what is `Unknown` here is a value, not an object that was given up on: it came \
         from code that is not followed, or from something that gives no known value",
      );
    }
    let mut causes: Vec<Rc<crate::heap::GivenUp>> = Vec::new();
    let mut stale = None;
    for object in objects {
      if self.scope.heap.is_stale(object) {
        stale.get_or_insert(object);
        continue;
      }
      let Some(why) = self.scope.heap.why(object) else {
        continue;
      };
      if causes.iter().any(|cause| Rc::ptr_eq(cause, &why)) {
        continue;
      }
      let Some(&(module, span)) = why.at.last() else {
        continue;
      };
      let file = (module != self.current).then(|| self.index.paths[module].clone());
      let name = self.object_name(object);
      revealed = revealed.with_label_in(file, span, format!("why: {name} {}", reasons_of(&why)));
      revealed = self.with_calls(revealed, &why);
      // What it was given up on for: another object given up on before it, in turn.
      let mut before = why.because.clone();
      for _ in 0..MAX_BEFORE {
        let Some(earlier) = before else {
          break;
        };
        if let Some(&(module, span)) = earlier.at.last() {
          let file = (module != self.current).then(|| self.index.paths[module].clone());
          let said = format!("which it was set on, given up on here before: {}", reasons_of(&earlier));
          revealed = revealed.with_label_in(file, span, said);
        }
        before = earlier.because.clone();
      }
      causes.push(why);
      if causes.len() == MAX_CAUSES {
        break;
      }
    }
    if causes.is_empty()
      && let Some(object) = stale
    {
      revealed = revealed.with_note(format!(
        "why: {} existed before this function was defined; checked on its own, a body sees \
         such objects without what they hold",
        self.object_name(object)
      ));
    }
    revealed
  }

  /// `revealed`, with a label at each call that led to where `why` was given up on, nearest
  /// first. The start of the module the reveal is in says nothing, and where the cause itself
  /// is marked needs no second label.
  fn with_calls(&self, mut revealed: Diagnostic, why: &crate::heap::GivenUp) -> Diagnostic {
    let Some((&marked, calls)) = why.at.split_last() else {
      return revealed;
    };
    for &(module, span) in calls.iter().rev().take(MAX_CALLS) {
      if (module == self.current && span == diagnostics::TextRange::default())
        || (module, span) == marked
      {
        continue;
      }
      let file = (module != self.current).then(|| self.index.paths[module].clone());
      revealed = revealed.with_label_in(file, span, call_label(span));
    }
    revealed
  }

  /// How an object is named in an explanation: `the SqliteDatabase object`, `a dict`.
  fn object_name(&self, object: ObjectRef) -> String {
    match object.kind {
      ObjectKind::Instance(class) => format!("the `{}` object", self.classes[class].name),
      ObjectKind::List => "a list".to_string(),
      ObjectKind::Set => "a set".to_string(),
      ObjectKind::Dict => "a dict".to_string(),
      ObjectKind::Plain => "an `object`".to_string(),
      ObjectKind::FunctionDict => "a function's `__dict__`".to_string(),
    }
  }
}

/// What gave an object up, in words, outermost first.
fn reasons_of(why: &crate::heap::GivenUp) -> String {
  match why.reasons.as_slice() {
    [] => "given up on".to_string(),
    reasons => reasons
      .iter()
      .map(|reason| reason.as_ref())
      .collect::<Vec<_>>()
      .join("; then "),
  }
}

impl TyCheck<'_> {
  /// Class `class` is now taken to be changed in a way not followed: why, if the run explains
  /// that and nothing has said so before.
  pub(super) fn note_class_given_up(&mut self, class: usize) {
    self.undo_mark_class(class);
    if let Some(why) = crate::heap::given_up() {
      self.classes[class].why.get_or_insert(why);
    }
  }

  /// What class `class` holds under `attr` is now given up on: why, as for
  /// [`TyCheck::note_class_given_up`].
  pub(super) fn note_class_attr_given_up(&mut self, class: usize, attr: &str) {
    self.undo_mark_class(class);
    if let Some(why) = crate::heap::given_up() {
      self.classes[class]
        .attr_why
        .entry(attr.to_string())
        .or_insert(why);
    }
  }
}

impl TyCheck<'_> {
  /// `revealed`, the report of what `arg` is, with why it is not known when `arg` reads an
  /// attribute of a class, or of an object of one, that the checker no longer takes to be as
  /// its definition says: the class, or one it inherits from, changed in a way not followed, or
  /// what it holds under the name given up on.
  pub(super) fn explain_class_read(&self, mut revealed: Diagnostic, arg: hir::ExprId) -> Diagnostic {
    let hir::Expr::Attribute { object, attr } = &self.module.exprs[arg] else {
      return revealed;
    };
    // What the object is, read without working it out again: a name, or a name's attribute.
    let held = match &self.module.exprs[*object] {
      hir::Expr::Name(name) => self.scope.lookup(name).cloned(),
      hir::Expr::Attribute { object, attr } => match &self.module.exprs[*object] {
        hir::Expr::Name(name) => self.scope.lookup(name).and_then(|held| self.held_under(held, attr)),
        _ => None,
      },
      _ => None,
    };
    let class = match &held {
      Some(Ty::Class { id, .. }) => Some(*id),
      Some(held) => self.class_of(held),
      None => None,
    };
    let Some(class) = class else {
      return revealed;
    };
    let mut said = 0;
    for base in self.classes[class].mro.clone() {
      let info = &self.classes[base];
      let what = if info.replaced {
        Some("was changed in a way not followed")
      } else if info.handed_on {
        Some("was handed to code that is not followed, which may change it")
      } else if info.set_by_name {
        Some("was given attributes under names that are not known")
      } else {
        None
      };
      if let Some(what) = what {
        revealed = self.label_class(revealed, base, what, info.why.as_deref());
        said += 1;
      }
      if let Some(why) = info.attr_why.get(attr.as_str()) {
        let what = format!("holds under `{attr}` what was given up on");
        revealed = self.label_class(revealed, base, &what, Some(why));
        said += 1;
      }
      if said >= MAX_CAUSES {
        break;
      }
    }
    if said == 0
      && let Some(held) = &held
      && let Some(why) = self.why_not_declared(held, class, attr)
    {
      let (at, what) = (why.at, format!("why: what objects of `{}` hold under `{attr}` is not known: {}", self.classes[class].name, why.what));
      return match at {
        Some((module, span)) => {
          let file = (module != self.current).then(|| self.index.paths[module].clone());
          revealed.with_label_in(file, span, what)
        }
        None => revealed.with_note(what),
      };
    }
    if said == 0 && self.is_opaque(class) {
      let name = &self.classes[class].name;
      revealed = revealed.with_note(format!(
        "why: `{name}`, or a class it inherits from, inherits from outside the project, or \
         answers attributes it does not have with `__getattr__`: what it does not define is \
         not known"
      ));
    }
    revealed
  }

  /// [`TyCheck::explain_class_read`]'s words for one class: a label where it happened, if that
  /// was recorded, or a note.
  fn label_class(
    &self,
    revealed: Diagnostic,
    class: usize,
    what: &str,
    why: Option<&crate::heap::GivenUp>,
  ) -> Diagnostic {
    let name = &self.classes[class].name;
    match why.and_then(|why| why.at.last().map(|site| (why, *site))) {
      Some((why, (module, span))) => {
        let file = (module != self.current).then(|| self.index.paths[module].clone());
        let mut revealed = revealed.with_label_in(
          file,
          span,
          format!("why: `{name}` {what}: {}", reasons_of(why)),
        );
        revealed = self.with_calls(revealed, why);
        revealed
      }
      None => revealed.with_note(format!("why: `{name}` {what}")),
    }
  }
}

/// What a site that led to where something was given up on is called: the call there, or,
/// at the start of a module, the module being imported.
fn call_label(span: diagnostics::TextRange) -> String {
  if span == diagnostics::TextRange::default() {
    "reached while this module was imported".to_string()
  } else {
    "reached through this call".to_string()
  }
}

impl TyCheck<'_> {
  /// Why `held`, an object of `class` that is only declared to be one (or any object, in a body
  /// gone through as it is declared), holds nothing known under `attr`: what keeps what the methods of the
  /// class give it from being known (see [`TyCheck::attributes_given_why`]). `None` where it holds
  /// something under the name after all, or where nothing gives it anything to say.
  fn why_not_declared(&self, held: &Ty, class: usize, attr: &str) -> Option<super::NotGiven> {
    let declared = self.as_declared || self.scope.heap.is_declared(held);
    if !declared || self.methods_of.is_none() || self.class_attribute(class, attr).is_some() {
      return None;
    }
    if let Ty::Instance { attrs, .. } = self.load(held)
      && attrs.contains_key(attr)
    {
      return None;
    }
    let stored = super::mangled(&self.classes[class].name, attr).into_owned();
    // Declared, as what says nothing known.
    for base in self.classes[class].mro.iter().rev() {
      if let Some((module, annotation)) = self.classes[*base].declared.get(&stored)
        && self.resolve(*module, annotation) == Ty::External
      {
        return Some(super::NotGiven {
          at: None,
          what: format!(
            "`{}` declares it `{annotation}`, which says nothing known here (an alias or a name \
             that is not followed, or a type that is not of the project or its stubs)",
            self.classes[*base].name
          ),
        });
      }
    }
    if self.attributes_declared_now(class).iter().any(|(known, _)| *known == stored) {
      return None;
    }
    let (given, mut why, none) = self.attributes_given_why(class, true);
    if given.contains_key(&stored) {
      return None;
    }
    if let Some(why) = why.remove(&stored) {
      return Some(why);
    }
    if let Some(none) = none {
      return Some(none);
    }
    Some(super::NotGiven {
      at: None,
      what: format!(
        "no method of `{}`, of a class it inherits from or of one that inherits from it sets \
         `{attr}` on its object, and no annotation declares it",
        self.classes[class].name
      ),
    })
  }
}

impl TyCheck<'_> {
  /// What `held`, an object of a class of the project, holds under `attr`, read without working
  /// anything out again: what it was given, or what objects of its class are declared to hold.
  fn held_under(&self, held: &Ty, attr: &str) -> Option<Ty> {
    let Ty::Instance { class, attrs, .. } = self.load(held) else {
      return None;
    };
    if let Some(found) = attrs.get(attr) {
      return Some(found.clone());
    }
    let stored = super::mangled(&self.classes[class].name, attr).into_owned();
    let declared = self.attributes_declared_now(class);
    let found = declared.iter().find(|(known, _)| *known == stored)?;
    Some(self.object_declared_of(&found.1))
  }
}

impl TyCheck<'_> {
  /// With `--why`, notes where `value`, given to variable `name` as `ty`, came from, where what
  /// it is is not known (see [`TyCheck::value_origin_of`]).
  pub(super) fn note_value_origin(&mut self, name: &str, value: ExprId, ty: &Ty) {
    if !crate::heap::explaining() {
      return;
    }
    let key = (self.current, self.fn_stack.last().and_then(|ctx| ctx.func), name.to_string());
    if !self.show(ty).to_string().contains("Unknown") {
      self.value_origins.remove(&key);
      return;
    }
    let said = self.origin_of(value, 0);
    self.value_origins.insert(key, (self.module.span(value), said));
  }

  /// What `value` is, said for where an unknown value came from: what was called, or what an
  /// attribute was read from, as far as `depth` steps back.
  fn origin_of(&self, value: ExprId, depth: usize) -> String {
    let shown = |expr: ExprId| match self.explained_values.get(&(self.current, expr)) {
      Some(ty) => format!("`{}`", self.show(ty)),
      None => "something not worked out".to_string(),
    };
    let exprs = &self.module.exprs;
    let value = match &exprs[value] {
      Expr::ForwardingCall { call, .. } => *call,
      Expr::Suspend(hir::SuspendKind::Await, Some(awaited)) => *awaited,
      _ => value,
    };
    match &exprs[value] {
      Expr::Call { callee, .. } | Expr::UnpackingCall { callee, .. }
        if !self.explained_values.contains_key(&(self.current, *callee))
          && let Expr::Attribute { object, attr } = &exprs[*callee] =>
      {
        let object_ty = self.explained_values.get(&(self.current, *object));
        let mut said = format!("a value from calling `.{attr}()` of {}", shown(*object));
        if depth < 2 && object_ty.is_some_and(|ty| self.show(ty).to_string().contains("Unknown")) {
          said = format!("{said} ({})", self.origin_of(*object, depth + 1));
        }
        said
      }
      Expr::Call { callee, .. } | Expr::UnpackingCall { callee, .. } => {
        let callee_ty = self.explained_values.get(&(self.current, *callee));
        let what = match callee_ty {
          Some(Ty::Function { .. }) => "a function of the project, which gives this",
          Some(Ty::BoundMethod { .. }) => "a method of the project, which gives this",
          Some(Ty::Class { .. }) => "a class of the project, which gives this when called",
          Some(ty) if self.show(ty).to_string().contains("Unknown") => "not known",
          Some(_) => "something outside the project, as it is declared",
          None => "not worked out",
        };
        let mut said = format!("a value from calling {}, {}", shown(*callee), what);
        if depth < 2
          && callee_ty.is_some_and(|ty| self.show(ty).to_string().contains("Unknown"))
        {
          said = format!("{said} ({})", self.origin_of(*callee, depth + 1));
        }
        said
      }
      Expr::Attribute { object, attr } => {
        let mut said = format!("a value from reading `{attr}` of {}", shown(*object));
        if depth < 2
          && self
            .explained_values
            .get(&(self.current, *object))
            .is_some_and(|ty| self.show(ty).to_string().contains("Unknown"))
        {
          said = format!("{said} ({})", self.origin_of(*object, depth + 1));
        }
        said
      }
      Expr::Name(name) => {
        let key = (self.current, self.fn_stack.last().and_then(|ctx| ctx.func), name.clone());
        match self.value_origins.get(&key) {
          Some((_, said)) if depth < 2 => format!("what `{name}` held, {said}"),
          _ => {
            let func = self.fn_stack.last().and_then(|ctx| ctx.func);
            let param = func.and_then(|id| self.def(id).params.iter().find(|param| param.name == *name));
            match param {
              Some(param) if param.annotation.is_some() => {
                format!("`{name}`, a parameter whose annotation gives nothing known")
              }
              Some(_) => format!("`{name}`, a parameter not annotated"),
              None => format!("`{name}`, which is not known here"),
            }
          }
        }
      }
      Expr::Subscript { .. } => "an item read with `[...]`".to_string(),
      _ => "a value from an expression not worked out".to_string(),
    }
  }

  /// `revealed`, the report of what `arg` is, with why the module variable it reads holds
  /// something not known, where it reads one (`name` bound in no function around it, or
  /// `module.name`) and that was noted: what made it so, and where.
  pub(super) fn explain_module_variable(&self, mut revealed: Diagnostic, arg: ExprId) -> Diagnostic {
    let exprs = &self.module.exprs;
    let (module, name) = match &exprs[arg] {
      Expr::Name(name) if !self.scope.is_local(name) => (self.current, name.clone()),
      Expr::Attribute { object, attr } => match self.explained_values.get(&(self.current, *object)) {
        Some(Ty::Module(module)) => match self.index.module(module) {
          Some(id) => (id, attr.clone()),
          None => return revealed,
        },
        _ => return revealed,
      },
      _ => return revealed,
    };
    // Bound more than once in the module, it may be bound to something else when a function
    // checked on its own runs.
    if module == self.current && self.scope.is_forgetting() && self.rebound_here().contains(&name) {
      return revealed.with_note(format!(
        "why: the module binds `{name}` more than once, so a function checked on its own may \
         find it bound to something else when it runs"
      ));
    }
    let Some(why) = crate::heap::module_variable_why(module, &name) else {
      // Given something not known where the module bound it, read in a function.
      if let Some((span, said)) = self.value_origins.get(&(module, None, name.clone()))
        && module == self.current
        && self.fn_stack.last().and_then(|ctx| ctx.func).is_some()
      {
        revealed = revealed.with_label(*span, format!("why: `{name}` given here {said}"));
      }
      return revealed;
    };
    let Some(&(at_module, span)) = why.at.last() else {
      return revealed.with_note(format!(
        "why: the module variable `{name}` was made to hold something not known: {}",
        reasons_of(&why)
      ));
    };
    let file = (at_module != self.current).then(|| self.index.paths[at_module].clone());
    revealed = revealed.with_label_in(
      file,
      span,
      format!("why: the module variable `{name}` was made to hold something not known here: {}", reasons_of(&why)),
    );
    self.with_calls(revealed, &why)
  }

  /// With `--why`, where the unknown value variable `name` holds came from, if noted.
  pub(super) fn value_origin_of(&self, name: &str) -> Option<(TextRange, String)> {
    let key = (self.current, self.fn_stack.last().and_then(|ctx| ctx.func), name.to_string());
    self.value_origins.get(&key).cloned()
  }
}
