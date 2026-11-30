//! Lexical scopes, including the bookkeeping for parameters whose duck constraints are still
//! being collected.

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::ty::Ty;

#[derive(Debug, Default)]
pub struct Frame {
  pub vars: IndexMap<String, Ty>,
  /// Parameters of the function being defined whose constraints may still grow.
  open_params: HashSet<String>,
  /// Final constraint of a parameter that was rebound in the body (its entry in `vars` now
  /// describes the new value, not the parameter).
  closed_params: IndexMap<String, Ty>,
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

  /// The constraint collected for parameter `name`.
  pub fn param_constraint(&self, name: &str) -> Ty {
    self
      .closed_params
      .get(name)
      .or_else(|| self.vars.get(name))
      .cloned()
      .unwrap_or(Ty::Unknown)
  }
}

#[derive(Debug)]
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
    let frame = self.frames.last_mut().unwrap();
    if frame.open_params.remove(name) {
      let constraint = frame.vars.get(name).cloned().unwrap_or(Ty::Unknown);
      frame.closed_params.insert(name.to_string(), constraint);
    }
    frame.vars.insert(name.to_string(), ty);
  }

  /// Records that the body being inferred reads `name.attr`. Returns the attribute's type when
  /// `name` is a parameter still collecting constraints, `None` otherwise.
  pub fn constrain_param(&mut self, name: &str, attr: &str) -> Option<Ty> {
    let frame = self.frames.last_mut().unwrap();
    if !frame.open_params.contains(name) {
      return None;
    }
    let ty = frame.vars.get_mut(name)?;
    if matches!(ty, Ty::Unknown) {
      *ty = Ty::Duck(IndexMap::new());
    }
    let Ty::Duck(attrs) = ty else { return None };
    Some(attrs.entry(attr.to_string()).or_insert(Ty::Unknown).clone())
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
