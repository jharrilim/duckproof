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
    if objects.is_empty() && self.show(ty).to_string().contains("Unknown") {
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
      let reasons = match why.reasons.as_slice() {
        [] => "given up on".to_string(),
        reasons => reasons.join("; then "),
      };
      revealed = revealed.with_label_in(file, span, format!("why: {name} {reasons}"));
      // The calls that led there, nearest first.
      let calls = why.at[..why.at.len() - 1].iter().rev().take(MAX_CALLS);
      for &(module, span) in calls {
        let file = (module != self.current).then(|| self.index.paths[module].clone());
        revealed = revealed.with_label_in(file, span, "reached through this call".to_string());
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

  /// How an object is named in an explanation: `the SqliteDatabase object`, `a dict`.
  fn object_name(&self, object: ObjectRef) -> String {
    match object.kind {
      ObjectKind::Instance(class) => format!("the `{}` object", self.classes[class].name),
      ObjectKind::List => "a list".to_string(),
      ObjectKind::Set => "a set".to_string(),
      ObjectKind::Dict => "a dict".to_string(),
    }
  }
}
