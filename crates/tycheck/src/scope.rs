//! Lexical scopes, including the bookkeeping for parameters whose duck constraints are still
//! being collected.
//!
//! A [`Scope`] is the state of one control-flow path. Branching clones it, each branch updates
//! its own copy, and [`Scope::merge`] joins the copies where the paths meet.

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::ty::{DuckAttr, Ty};

/// Guard entry meaning "any attribute of this name" (e.g. after `isinstance`).
const ANY_ATTR: &str = "*";

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Frame {
  pub vars: IndexMap<String, Ty>,
  /// Parameters of the function being defined whose constraints may still grow. Their entry in
  /// `vars` is the constraint collected on this path so far.
  open_params: HashSet<String>,
  /// Final constraint of a parameter that was rebound in the body (its entry in `vars` now
  /// describes the new value, not the parameter).
  closed_params: IndexMap<String, Ty>,
  /// `(name, attr)` pairs this path has tested for (e.g. `hasattr(name, "attr")`), so reading
  /// them places no requirement on callers.
  guarded: HashSet<(String, String)>,
}

impl Frame {
  /// Frame for inferring a function definition: every parameter starts unconstrained.
  pub fn for_definition<'a>(params: impl Iterator<Item = &'a str>) -> Self {
    let mut frame = Frame::default();
    for name in params {
      frame.vars.insert(name.to_string(), Ty::Unknown);
      frame.open_params.insert(name.to_string());
    }
    frame
  }

  /// The constraint this path has collected for parameter `name`.
  pub fn param_constraint(&self, name: &str) -> Ty {
    self
      .closed_params
      .get(name)
      .or_else(|| self.vars.get(name))
      .cloned()
      .unwrap_or(Ty::Unknown)
  }

  fn is_param(&self, name: &str) -> bool {
    self.open_params.contains(name) || self.closed_params.contains_key(name)
  }

  fn is_guarded(&self, name: &str, attr: &str) -> bool {
    self.guarded.contains(&(name.to_string(), attr.to_string()))
      || self
        .guarded
        .contains(&(name.to_string(), ANY_ATTR.to_string()))
  }

  /// Joins the state of another path into this one.
  pub fn merge(&mut self, other: Frame) {
    // Parameter constraints first, while both sides still say what each path required.
    let params: Vec<String> = self
      .vars
      .keys()
      .filter(|name| self.is_param(name) || other.is_param(name))
      .cloned()
      .collect();
    let mut closed = IndexMap::new();
    for name in &params {
      let constraint = self
        .param_constraint(name)
        .join_constraint(&other.param_constraint(name));
      let still_open = self.open_params.contains(name) && other.open_params.contains(name);
      if still_open {
        self.vars.insert(name.clone(), constraint);
      } else {
        // Rebound on at least one path: the variable no longer stands for the parameter.
        let value = match (self.vars.get(name), other.vars.get(name)) {
          (Some(a), Some(b)) => a.join(b),
          _ => Ty::Unknown,
        };
        self.vars.insert(name.clone(), value);
        self.open_params.remove(name);
        closed.insert(name.clone(), constraint);
      }
    }
    self.closed_params = closed;

    for (name, ty) in other.vars {
      if params.contains(&name) {
        continue;
      }
      // TODO: a name bound on only one path is possibly unbound; for now it keeps its type.
      let joined = match self.vars.get(&name) {
        Some(existing) => existing.join(&ty),
        None => ty,
      };
      self.vars.insert(name, joined);
    }

    self.guarded.retain(|guard| other.guarded.contains(guard));
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scope {
  /// `frames[0]` is the module scope.
  frames: Vec<Frame>,
}

impl Default for Scope {
  fn default() -> Self {
    Self {
      frames: vec![Frame::default()],
    }
  }
}

impl Scope {
  pub fn push(&mut self, frame: Frame) {
    self.frames.push(frame);
  }

  pub fn pop(&mut self) -> Frame {
    assert!(self.frames.len() > 1, "cannot pop the module frame");
    self.frames.pop().unwrap()
  }

  pub fn module_frame(&self) -> &Frame {
    &self.frames[0]
  }

  pub fn current_frame(&self) -> &Frame {
    self.frames.last().unwrap()
  }

  fn current_frame_mut(&mut self) -> &mut Frame {
    self.frames.last_mut().unwrap()
  }

  /// Joins the state of another path, forked from the same point, into this one.
  pub fn merge(&mut self, other: Scope) {
    debug_assert_eq!(self.frames.len(), other.frames.len());
    for (frame, other) in self.frames.iter_mut().zip(other.frames) {
      frame.merge(other);
    }
  }

  /// Replaces whatever differs from `other` (a later state of the same path) with `Unknown`.
  pub fn forget_differences(&mut self, other: &Scope) {
    for (frame, other) in self.frames.iter_mut().zip(&other.frames) {
      for (name, ty) in frame.vars.iter_mut() {
        if other.vars.get(name) != Some(&*ty) {
          *ty = Ty::Unknown;
        }
      }
      for (name, constraint) in frame.closed_params.iter_mut() {
        if other.closed_params.get(name) != Some(&*constraint) {
          *constraint = Ty::Unknown;
        }
      }
    }
  }

  pub fn lookup(&self, name: &str) -> Option<&Ty> {
    self
      .frames
      .iter()
      .rev()
      .find_map(|frame| frame.vars.get(name))
  }

  pub fn lookup_mut(&mut self, name: &str) -> Option<&mut Ty> {
    self
      .frames
      .iter_mut()
      .rev()
      .find_map(|frame| frame.vars.get_mut(name))
  }

  /// Binds `name` in the innermost frame.
  pub fn define(&mut self, name: &str, ty: Ty) {
    let frame = self.current_frame_mut();
    if frame.open_params.remove(name) {
      let constraint = frame.vars.get(name).cloned().unwrap_or(Ty::Unknown);
      frame.closed_params.insert(name.to_string(), constraint);
    }
    frame.guarded.retain(|(guarded, _)| guarded != name);
    frame.vars.insert(name.to_string(), ty);
  }

  /// Replaces the type of an existing binding with what this path has learned about it, without
  /// rebinding it.
  pub fn narrow(&mut self, name: &str, ty: Ty) {
    if let Some(slot) = self.lookup_mut(name) {
      *slot = ty;
    }
  }

  /// Whether `name` is a parameter of the function being defined that is still collecting
  /// constraints.
  pub fn is_open_param(&self, name: &str) -> bool {
    self.current_frame().open_params.contains(name)
  }

  /// Records that this path has checked `name` for `attr` (`None`: for its whole type), so
  /// reading it places no requirement on callers.
  pub fn guard(&mut self, name: &str, attr: Option<&str>) {
    let attr = attr.unwrap_or(ANY_ATTR).to_string();
    self
      .current_frame_mut()
      .guarded
      .insert((name.to_string(), attr));
  }

  /// The duck constraint of open parameter `name`, created if the parameter is unconstrained.
  /// `None` when the parameter cannot take further attribute requirements on this path.
  fn open_duck(&mut self, name: &str) -> Option<&mut IndexMap<String, DuckAttr>> {
    let frame = self.current_frame_mut();
    if !frame.open_params.contains(name) {
      return None;
    }
    let ty = frame.vars.get_mut(name)?;
    match ty {
      Ty::Unknown => *ty = Ty::Duck(IndexMap::new()),
      // Using an attribute rules out the `None` that an earlier path allowed.
      Ty::Union(members) => {
        if let [Ty::None, duck @ Ty::Duck(_)] | [duck @ Ty::Duck(_), Ty::None] = &members[..] {
          *ty = duck.clone();
        }
      }
      _ => {}
    }
    match ty {
      Ty::Duck(attrs) => Some(attrs),
      _ => None,
    }
  }

  /// Records that the body being inferred reads `name.attr`. Returns the attribute's type when
  /// `name` is a parameter still collecting constraints, `None` otherwise.
  pub fn constrain_param(&mut self, name: &str, attr: &str) -> Option<Ty> {
    if self.is_open_param(name) && self.current_frame().is_guarded(name, attr) {
      return Some(Ty::Unknown);
    }
    let attrs = self.open_duck(name)?;
    let entry = attrs.entry(attr.to_string()).or_insert(DuckAttr {
      ty: Ty::Unknown,
      required: true,
    });
    entry.required = true;
    Some(entry.ty.clone())
  }

  /// Passing open parameter `name` to a function that requires `required` makes those
  /// requirements this function's too.
  pub fn propagate_constraint(&mut self, name: &str, required: &IndexMap<String, DuckAttr>) {
    if !self.is_open_param(name) {
      return;
    }
    let guarded: Vec<bool> = required
      .keys()
      .map(|attr| self.current_frame().is_guarded(name, attr))
      .collect();
    let Some(attrs) = self.open_duck(name) else {
      return;
    };
    for ((attr, required), guarded) in required.iter().zip(guarded) {
      if guarded {
        continue;
      }
      let entry = attrs.entry(attr.clone()).or_insert(DuckAttr {
        ty: Ty::Unknown,
        required: false,
      });
      entry.required |= required.required;
      if entry.ty == Ty::Unknown {
        entry.ty = required.ty.clone();
      }
    }
  }

  /// Leaves every frame but the module's so a function body can be evaluated for a call.
  /// Restore with [`Scope::exit_call`].
  pub fn enter_call(&mut self) -> Vec<Frame> {
    self.frames.split_off(1)
  }

  pub fn exit_call(&mut self, saved: Vec<Frame>) {
    self.frames.truncate(1);
    self.frames.extend(saved);
  }
}
