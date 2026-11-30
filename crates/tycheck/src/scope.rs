//! Lexical scopes, including the bookkeeping for parameters whose duck constraints are still
//! being collected.
//!
//! A [`Scope`] is the state of one control-flow path. Branching clones it, each branch updates
//! its own copy, and [`Scope::merge`] joins the copies where the paths meet.

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::ty::{DuckAttr, ITER, Ty};

/// Guard entry meaning "any attribute of this name" (e.g. after `isinstance`).
const ANY_ATTR: &str = "*";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
  Module,
  #[default]
  Function,
  /// A class body. Its names are not visible from the functions defined in it.
  Class,
}

/// How a function body declared a name that lives in another scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Declared {
  Global,
  Nonlocal,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Frame {
  pub vars: IndexMap<String, Ty>,
  pub kind: FrameKind,
  /// Identifies one run of a function body, so a function defined during it can find this
  /// frame again when called. Copies of the frame on other paths share it.
  pub activation: u32,
  /// Parameters of the function being defined whose constraints may still grow. Their entry in
  /// `vars` is the constraint collected on this path so far.
  open_params: HashSet<String>,
  /// Final constraint of a parameter that was rebound in the body (its entry in `vars` now
  /// describes the new value, not the parameter).
  closed_params: IndexMap<String, Ty>,
  /// `(name, attr)` pairs this path has tested for (e.g. `hasattr(name, "attr")`), so reading
  /// them places no requirement on callers.
  guarded: HashSet<(String, String)>,
  /// Loop variables standing for the elements of a parameter, by the parameter they come
  /// from. While its loop is being inferred, such a variable collects constraints as a
  /// parameter does; they become what the parameter's elements must provide.
  elements: IndexMap<String, String>,
  /// Names declared `global` or `nonlocal` in this body.
  declared: IndexMap<String, Declared>,
  /// Names in this frame that code we do not evaluate can reach at any time, so what they hold
  /// is never known for long. `true` when that code may also rebind the name.
  volatile: IndexMap<String, bool>,
}

impl Frame {
  pub fn class() -> Self {
    Frame {
      kind: FrameKind::Class,
      ..Frame::default()
    }
  }

  /// Frame for inferring a function definition: every parameter starts unconstrained.
  pub fn for_definition<'a>(params: impl Iterator<Item = &'a str>) -> Self {
    let mut frame = Frame::default();
    for name in params {
      frame.vars.insert(name.to_string(), Ty::Unknown);
      frame.open_params.insert(name.to_string());
    }
    frame
  }

  /// The constraint this path has collected for parameter `name`, including what the loops
  /// still being inferred require of its elements.
  pub fn param_constraint(&self, name: &str) -> Ty {
    let mut constraint = self
      .closed_params
      .get(name)
      .or_else(|| self.vars.get(name))
      .cloned()
      .unwrap_or(Ty::Unknown);
    for (element, of) in &self.elements {
      if of == name {
        constraint = constraint.requiring_elements(&self.param_constraint(element));
      }
    }
    constraint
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
    self.declared.extend(other.declared);
    self.elements.extend(other.elements);
    for (name, rebound) in other.volatile {
      *self.volatile.entry(name).or_insert(false) |= rebound;
    }
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scope {
  /// The frames names resolve in, outermost first. `frames[0]` is the module scope.
  frames: Vec<Frame>,
  /// Frames of callers that the function being evaluated cannot see, with the number of frames
  /// that stayed visible. They are still part of the program state: an object they hold may be
  /// changed by the callee.
  hidden: Vec<(usize, Vec<Frame>)>,
}

impl Default for Scope {
  fn default() -> Self {
    let module = Frame {
      kind: FrameKind::Module,
      ..Frame::default()
    };
    Self {
      frames: vec![module],
      hidden: Vec::new(),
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
    for ((_, frames), (_, others)) in self.hidden.iter_mut().zip(other.hidden) {
      for (frame, other) in frames.iter_mut().zip(others) {
        frame.merge(other);
      }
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

  /// Names of the variables whose type differs from what it was in `before`, an earlier state
  /// of the same path.
  pub fn changed_names(&self, before: &Scope) -> Vec<String> {
    let mut changed = Vec::new();
    for (frame, before) in self.frames.iter().zip(&before.frames) {
      for (name, ty) in &frame.vars {
        if before.vars.get(name) != Some(ty) && !changed.contains(name) {
          changed.push(name.clone());
        }
      }
    }
    changed
  }

  /// Forgets the values of every variable, keeping its type. Used when inferring a function
  /// definition: the body runs later, when the variables around it may hold something else.
  pub fn forget_values(&mut self) {
    for frame in &mut self.frames {
      for ty in frame.vars.values_mut() {
        *ty = match &*ty {
          // A variable that is `None` now is usually assigned something later.
          Ty::None => Ty::Unknown,
          ty => ty.deconst(),
        };
      }
    }
  }

  /// Index of the frame in which `name` resolves, as seen from the innermost frame.
  fn resolve(&self, name: &str) -> Option<usize> {
    let last = self.frames.len() - 1;
    if self.frames[last].declared.get(name) == Some(&Declared::Global) {
      return self.frames[0].vars.contains_key(name).then_some(0);
    }
    (0..=last).rev().find(|index| {
      let frame = &self.frames[*index];
      // A class body's names are visible only in the class body itself.
      (*index == last || frame.kind != FrameKind::Class) && frame.vars.contains_key(name)
    })
  }

  pub fn lookup(&self, name: &str) -> Option<&Ty> {
    let index = self.resolve(name)?;
    self.frames[index].vars.get(name)
  }

  pub fn lookup_mut(&mut self, name: &str) -> Option<&mut Ty> {
    let index = self.resolve(name)?;
    self.frames[index].vars.get_mut(name)
  }

  /// Declares names of the current function body `global` or `nonlocal`.
  pub fn declare(&mut self, names: &[String], declared: Declared) {
    let frame = self.current_frame_mut();
    for name in names {
      frame.declared.insert(name.clone(), declared);
    }
  }

  /// Index of the frame an assignment to `name` in the innermost frame binds it in: that frame,
  /// unless the name was declared `global` or `nonlocal` there.
  fn binding_frame(&self, name: &str) -> usize {
    let last = self.frames.len() - 1;
    match self.frames[last].declared.get(name) {
      Some(Declared::Global) => 0,
      Some(Declared::Nonlocal) => (1..last)
        .rev()
        .find(|index| {
          let frame = &self.frames[*index];
          frame.kind != FrameKind::Class && frame.vars.contains_key(name)
        })
        .unwrap_or(last),
      None => last,
    }
  }

  /// Marks `name`, as seen from the innermost frame, as reachable at any time by code we do not
  /// evaluate (`rebound`: which may also assign it). A name not bound yet is taken to be a
  /// module variable.
  pub fn mark_volatile(&mut self, name: &str, rebound: bool) {
    let index = self.resolve(name).unwrap_or(0);
    *self.frames[index]
      .volatile
      .entry(name.to_string())
      .or_insert(false) |= rebound;
  }

  /// Whether an assignment to `name` binds a volatile name, and if so whether unseen code may
  /// rebind it.
  pub fn volatility(&self, name: &str) -> Option<bool> {
    let frame = &self.frames[self.binding_frame(name)];
    frame.volatile.get(name).copied()
  }

  /// Binds `name` where an assignment in the innermost frame binds it.
  pub fn define(&mut self, name: &str, ty: Ty) {
    let target = self.binding_frame(name);
    let frame = &mut self.frames[target];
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

  /// Walks every value held anywhere in the program state, including by callers whose frames
  /// the current function cannot see. See [`Ty::walk_mut`].
  pub fn walk_values_mut(&mut self, visit: &mut impl FnMut(&mut Ty) -> bool) {
    let hidden = self.hidden.iter_mut().flat_map(|(_, frames)| frames);
    for frame in self.frames.iter_mut().chain(hidden) {
      for ty in frame.vars.values_mut() {
        ty.walk_mut(visit);
      }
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

  /// Records that the body being inferred uses `name.attr` in a way that requires it to be
  /// `required` (for instance, calls it), joining that with what earlier uses required.
  pub fn constrain_param_as(&mut self, name: &str, attr: &str, required: Ty) {
    if !self.is_open_param(name) || self.current_frame().is_guarded(name, attr) {
      return;
    }
    let Some(attrs) = self.open_duck(name) else {
      return;
    };
    let entry = attrs.entry(attr.to_string()).or_insert(DuckAttr {
      ty: Ty::Unknown,
      required: true,
    });
    entry.required = true;
    entry.ty = match &entry.ty {
      Ty::Unknown => required,
      earlier => Ty::union([earlier.clone(), required]),
    };
  }

  /// Records that the body being inferred iterates over parameter `name`, each element being
  /// required to meet `element`. Returns whether `name` is a parameter that can take the
  /// requirement.
  pub fn constrain_param_elements(&mut self, name: &str, element: &Ty) -> bool {
    if self.current_frame().is_guarded(name, ITER) || self.open_duck(name).is_none() {
      return false;
    }
    let frame = self.current_frame_mut();
    if let Some(constraint) = frame.vars.get_mut(name) {
      *constraint = std::mem::replace(constraint, Ty::Unknown).requiring_elements(element);
    }
    true
  }

  /// Starts collecting what a loop over parameter `of` requires of its elements, through the
  /// loop variable `element`. Returns `false`, leaving everything as it was, if `of` cannot
  /// take the requirement.
  pub fn open_element(&mut self, of: &str, element: &str) -> bool {
    // Not when the loop variable is itself a parameter of the function: its own constraint
    // would be lost.
    let frame = self.current_frame();
    let own_param = frame.is_param(element) && !frame.elements.contains_key(element);
    if of == element || own_param || !self.constrain_param_elements(of, &Ty::Never) {
      return false;
    }
    let frame = self.current_frame_mut();
    frame.vars.insert(element.to_string(), Ty::Unknown);
    frame.open_params.insert(element.to_string());
    frame.closed_params.shift_remove(element);
    frame.guarded.retain(|(guarded, _)| guarded != element);
    frame.elements.insert(element.to_string(), of.to_string());
    true
  }

  /// Ends what [`Scope::open_element`] started on this path: what the loop variable collected
  /// becomes a requirement on the elements of the parameter it came from.
  pub fn close_element(&mut self, element: &str) {
    let frame = self.current_frame_mut();
    let Some(of) = frame.elements.get(element).cloned() else {
      return;
    };
    let required = frame.param_constraint(element);
    frame.elements.shift_remove(element);
    frame.open_params.remove(element);
    frame.closed_params.shift_remove(element);
    // After the loop it is an ordinary variable holding some element.
    frame.vars.insert(element.to_string(), Ty::Unknown);

    let constraint = match frame.closed_params.get_mut(&of) {
      Some(closed) => Some(closed),
      None => frame.vars.get_mut(&of),
    };
    if let Some(constraint) = constraint {
      *constraint = std::mem::replace(constraint, Ty::Unknown).requiring_elements(&required);
    }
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

  /// Activation of the innermost function (or module) frame: where a function defined now
  /// finds the names around it.
  pub fn home_activation(&self) -> u32 {
    let home = self
      .frames
      .iter()
      .rev()
      .find(|f| f.kind != FrameKind::Class);
    home.map_or(0, |frame| frame.activation)
  }

  /// The function frames enclosing the innermost one, for a function defined in it to keep
  /// once those frames are gone.
  pub fn enclosing_function_frames(&self) -> Vec<Frame> {
    let enclosing = &self.frames[1..];
    enclosing
      .iter()
      .filter(|frame| frame.kind != FrameKind::Class)
      .cloned()
      .collect()
  }

  /// Leaves the scope a function is called from for the one it was defined in. If the run of the
  /// enclosing function that defined it (`home`) is still in progress, that is its frames;
  /// otherwise `captured`, the frames as that run left them. Restore with [`Scope::exit_call`].
  pub fn enter_call(&mut self, home: u32, captured: Option<&[Frame]>) {
    let live = self
      .frames
      .iter()
      .rposition(|frame| frame.kind != FrameKind::Class && frame.activation == home);
    let keep = live.map_or(1, |index| index + 1);
    let callers = self.frames.split_off(keep);
    self.hidden.push((keep, callers));
    if live.is_none() {
      self
        .frames
        .extend(captured.unwrap_or_default().iter().cloned());
    }
  }

  pub fn exit_call(&mut self) {
    let (keep, callers) = self.hidden.pop().expect("exit_call follows enter_call");
    self.frames.truncate(keep);
    self.frames.extend(callers);
  }
}
