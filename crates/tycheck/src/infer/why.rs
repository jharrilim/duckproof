//! Why what `reveal_type` shows is not known, when the run explains that (`duckproof check
//! --why`): for each object in it that was given up on, where, why, and through which calls.

use std::rc::Rc;

use diagnostics::Diagnostic;

use super::TyCheck;
use crate::ty::{ObjectKind, ObjectRef, Ty};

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
