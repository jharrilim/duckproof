//! Where the body of a function uses a parameter in the ways its constraint requires: what an
//! argument that lacks something is traced to, down to the line that raises.
//!
//! A constraint (`Protocol[name]`) is a type, and says nothing of where it came from. The places
//! are noted beside it, in the order the body is gone through, while the definition is inferred
//! ([`TyCheck::note_use`]), and looked up only once an argument is refused
//! ([`TyCheck::trace_need`]).

use diagnostics::{Diagnostic, Rule, TextRange};

use super::TyCheck;
use crate::infer::call::CONTAINS;
use crate::ty::{CALL, ITER, RcStr};
use hir::{Expr, ExprId, FunctionDef};

/// The most places shown between a call and the line that raises: those nearest to that line.
const MOST_SHOWN: usize = 5;

/// The most uses of one thing shown, each reached on some paths only.
const MOST_USES: usize = 3;

/// One use of a parameter, or of a loop variable standing for its items.
#[derive(Clone, PartialEq)]
pub(crate) struct Use {
  /// The expression that names it.
  expr: ExprId,
  /// The parameter, where the expression names it by another name (`q = p`).
  of: Option<String>,
  need: Need,
  /// How deep in conditions of the body it is.
  depth: u32,
}

#[derive(Clone, PartialEq)]
pub(super) enum Need {
  /// Read in this expression, `expr.attr`.
  Attr(ExprId),
  /// Syntax a method of this name answers (`expr[i]`).
  Method(Box<str>),
  Call,
  /// Handed to a library function that calls it.
  Callable,
  Iterate,
  /// A loop goes through it, each item held by this variable.
  Items(String),
  /// Given to a function for the parameter at this place, which the function requires things of.
  Given(usize, usize),
}

/// Why an argument is refused: in words, and what of it is missing, from the outside in
/// (`[ITER, "name"]` for the attribute `name` of its items).
pub(super) struct Violation {
  pub(super) reason: String,
  pub(super) missing: Vec<RcStr>,
}

impl Violation {
  pub(super) fn new(reason: impl Into<String>) -> Self {
    Self {
      reason: reason.into(),
      missing: Vec::new(),
    }
  }

  /// This, of what `name` of the argument is.
  pub(super) fn of(mut self, name: &RcStr) -> Self {
    self.missing.insert(0, name.clone());
    self
  }

  pub(super) fn reworded(self, reason: String) -> Self {
    Self { reason, ..self }
  }
}

/// A place shown under a finding: the module it is in, where, and what is done there.
type Place = (usize, TextRange, String);

impl<'m> TyCheck<'m> {
  /// The body being inferred uses `expr`, which names a parameter still collecting constraints.
  pub(super) fn note_use(&mut self, expr: ExprId, need: Need) {
    let Expr::Name(name) = &self.module.exprs[expr] else {
      return;
    };
    let of = self.scope.alias_of(name);
    let depth = self.depth();
    if let Some(ctx) = self.fn_stack.last_mut() {
      let depth = depth.saturating_sub(ctx.began_at);
      let used = Use { expr, of, need, depth };
      // The passes of a loop note the same again.
      if ctx.uses.last() != Some(&used) {
        ctx.uses.push(used);
      }
    }
  }

  /// Where `func`, and what it hands its parameter `param` to, first does what needs `missing` of it:
  /// the calls on the way, then the use itself. Empty where that was not noted.
  pub(super) fn trace_need(&self, func: usize, param: usize, missing: &[RcStr]) -> Vec<Place> {
    let def: &FunctionDef = self.functions[func].def;
    match def.params.get(param) {
      Some(param) if !missing.is_empty() => self
        .trace_from(func, (0, 0), &param.name, missing, &mut Vec::new())
        .unwrap_or_default(),
      _ => Vec::new(),
    }
  }

  /// [`Self::trace_need`] of what `name` holds from use `start` on, in code `base` deep in conditions:
  /// what is deeper is reached on some paths only.
  fn trace_from(
    &self,
    func: usize,
    (start, base): (usize, u32),
    name: &str,
    missing: &[RcStr],
    seen: &mut Vec<(usize, usize)>,
  ) -> Option<Vec<Place>> {
    let function = &self.functions[func];
    let module = &self.modules[function.module];
    let whole = missing.len() == 1;
    // Several uses, where each before the last is reached on some paths only.
    let mut uses: Vec<Place> = Vec::new();
    for (index, used) in function.uses.iter().enumerate().skip(start) {
      let Expr::Name(written) = &module.exprs[used.expr] else {
        continue;
      };
      // Another loop with a variable of the name: what follows is of its items.
      if start > 0 && matches!(&used.need, Need::Items(variable) if variable == name) {
        break;
      }
      if used.of.as_ref().unwrap_or(written) != name {
        continue;
      }
      let sometimes = used.depth > base;
      let place = |expr: ExprId, what: String| {
        let what = if sometimes { format!("{what}, on some paths") } else { what };
        (function.module, module.span(expr), what)
      };
      let found = match &used.need {
        Need::Attr(read) => match &module.exprs[*read] {
          Expr::Attribute { attr, .. } if whole && missing[0] == attr.as_str() => {
            Some(place(*read, format!("`{written}.{attr}` is read here")))
          }
          _ => None,
        },
        Need::Method(method) if whole && missing[0] == **method => Some(place(
          used.expr,
          match &**method == CONTAINS {
            true => format!("`in` looks through `{written}` here"),
            false => format!("`{written}` needs `{method}` here"),
          },
        )),
        Need::Call if whole && missing[0] == CALL => {
          Some(place(used.expr, format!("`{written}` is called here")))
        }
        Need::Callable if whole && missing[0] == CALL => {
          Some(place(used.expr, format!("`{written}` has to be callable here")))
        }
        Need::Iterate | Need::Items(_) if whole && missing[0] == ITER => {
          Some(place(used.expr, format!("`{written}` is iterated over here")))
        }
        Need::Items(variable) if missing[0] == ITER && uses.is_empty() => {
          // The body of a loop is a condition of its own.
          if let Some(places) = self.trace_from(func, (index + 1, used.depth + 1), variable, &missing[1..], seen) {
            return Some(places);
          }
          None
        }
        Need::Given(callee, param) if uses.is_empty() && !seen.contains(&(*callee, *param)) => {
          seen.push((*callee, *param));
          let given = &self.functions[*callee].def;
          if let Some(to) = given.params.get(*param)
            && let Some(mut places) = self.trace_from(*callee, (0, 0), &to.name, missing, seen)
          {
            let what = format!("`{written}` is passed to `{}` here", given.name);
            places.insert(0, place(used.expr, what));
            return Some(places);
          }
          None
        }
        _ => None,
      };
      if let Some(found) = found
        && !uses.contains(&found)
      {
        uses.push(found);
        if !sometimes || uses.len() == MOST_USES {
          break;
        }
      }
    }
    (!uses.is_empty()).then_some(uses)
  }

  /// `finding` with `places` shown under it, those nearest to where it raises if there are many.
  pub(super) fn with_places(&self, mut finding: Diagnostic, places: Vec<Place>) -> Diagnostic {
    let left_out = places.len().saturating_sub(MOST_SHOWN);
    for (module, span, what) in places.into_iter().skip(left_out) {
      let file = (module != self.current).then(|| self.index.paths[module].clone());
      finding = finding.with_label_in(file, span, what);
    }
    self.with_left_out(finding, left_out)
  }

  fn with_left_out(&self, finding: Diagnostic, left_out: usize) -> Diagnostic {
    match left_out {
      0 => finding,
      1 => finding.with_note("1 call before these is not shown"),
      many => finding.with_note(format!("{many} calls before these are not shown")),
    }
  }

  /// `failure`, found here in a call that is followed, with the way to it in place of its labels: the
  /// calls followed inside the outermost one, and where it is raised, called `raised`.
  pub(super) fn with_way(&self, mut failure: Diagnostic, raised: &str) -> Diagnostic {
    let here = &self.index.paths[self.current];
    let further = std::mem::take(&mut failure.labels);
    for (module, call) in &self.following.calls {
      // The call whose own argument is refused is no step on the way to it.
      if *module != self.current || !call.contains_range(failure.span) {
        let file = self.index.paths[*module].clone();
        failure = failure.with_label_in(Some(file), *call, "through this call");
      }
    }
    // An argument refused raises further in, where that is known.
    let refused = failure.rule.problem() == Rule::DuckConstraint && !further.is_empty();
    let what = if refused { "with this argument" } else { raised };
    let span = failure.span;
    failure = failure.with_label_in(Some(here.clone()), span, what);
    if refused {
      for label in further {
        let file = label.file.unwrap_or_else(|| here.clone());
        failure = failure.with_label_in(Some(file), label.span, label.message);
      }
    }
    failure
  }

  /// `finding`, about a call that fails by `failure`, with the way to that (see [`Self::with_way`]).
  pub(super) fn with_way_of(&self, mut finding: Diagnostic, failure: Diagnostic) -> Diagnostic {
    let left_out = failure.labels.len().saturating_sub(MOST_SHOWN);
    for label in failure.labels.into_iter().skip(left_out) {
      let file = label.file.filter(|file| *file != self.index.paths[self.current]);
      finding = finding.with_label_in(file, label.span, label.message);
    }
    self.with_left_out(finding, left_out)
  }
}
