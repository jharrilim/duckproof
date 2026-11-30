//! Lexical scopes, including the bookkeeping for parameters whose duck constraints are still
//! being collected.
//!
//! A [`Scope`] is the state of one control-flow path. Branching clones it, each branch updates
//! its own copy, and [`Scope::merge`] joins the copies where the paths meet.

use std::collections::HashSet;
use std::rc::Rc;

use indexmap::IndexMap;

use crate::ty::{DuckAttr, ITER, Ty};

/// Forgets the values of a frame's variables, keeping their types.
fn forget_frame_values(frame: &mut Shared) {
  for ty in frame.vars.values_mut() {
    *ty = ty.forgotten();
  }
}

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
  /// Parameters that have been handed to code that may set attributes on them. What the body
  /// reads from one afterwards may have been put there by that code, so it is not required of
  /// the caller.
  tainted: HashSet<String>,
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
    self.tainted.extend(other.tainted);
    self.elements.extend(other.elements);
    for (name, rebound) in other.volatile {
      *self.volatile.entry(name).or_insert(false) |= rebound;
    }
  }
}

/// A frame that copies of a [`Scope`] share until one of them changes it. Copying a scope is
/// then cheap however much state the program has, which matters because every branch copies
/// the scope and most branches touch one frame.
#[derive(Debug, Clone)]
struct Shared(Rc<Frame>);

impl Shared {
  fn new(frame: Frame) -> Self {
    Shared(Rc::new(frame))
  }

  fn into_frame(self) -> Frame {
    Rc::unwrap_or_clone(self.0)
  }

  fn same(&self, other: &Shared) -> bool {
    Rc::ptr_eq(&self.0, &other.0)
  }

  /// Joins another path's copy of this frame into it; nothing to do if neither changed it.
  fn merge(&mut self, other: Shared) {
    if !self.same(&other) {
      Frame::merge(self, other.into_frame());
    }
  }
}

impl std::ops::Deref for Shared {
  type Target = Frame;

  fn deref(&self) -> &Frame {
    &self.0
  }
}

/// Changing a shared frame gives this copy of the scope its own.
impl std::ops::DerefMut for Shared {
  fn deref_mut(&mut self) -> &mut Frame {
    Rc::make_mut(&mut self.0)
  }
}

impl PartialEq for Shared {
  fn eq(&self, other: &Shared) -> bool {
    self.same(other) || *self.0 == *other.0
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scope {
  /// The frames names resolve in, outermost first. `frames[0]` is the module scope.
  frames: Vec<Shared>,
  /// Frames of callers that the function being evaluated cannot see, with the number of frames
  /// that stayed visible. They are still part of the program state: an object they hold may be
  /// changed by the callee.
  hidden: Vec<(usize, Vec<Shared>, usize, Option<u32>)>,
  /// The module `frames[0]` belongs to.
  current_module: usize,
  /// The module scope of every other module that has been run. A module's frame has the
  /// module's index as its activation.
  modules: IndexMap<usize, Shared>,
  /// The frames of function runs that have ended but that functions defined in them still
  /// refer to, by activation: the variables a closure closes over, which it can still change.
  closed: Rc<IndexMap<u32, Vec<Shared>>>,
  /// A function definition is being inferred: the values of the variables around it are not
  /// to be relied on. See [`Scope::forget_values`].
  forgetting: bool,
}

impl Default for Scope {
  fn default() -> Self {
    let module = Frame {
      kind: FrameKind::Module,
      ..Frame::default()
    };
    Self {
      frames: vec![Shared::new(module)],
      hidden: Vec::new(),
      current_module: 0,
      modules: IndexMap::new(),
      closed: Rc::new(IndexMap::new()),
      forgetting: false,
    }
  }
}

impl Scope {
  pub fn push(&mut self, frame: Frame) {
    self.frames.push(Shared::new(frame));
  }

  pub fn pop(&mut self) -> Frame {
    assert!(self.frames.len() > 1, "cannot pop the module frame");
    self.frames.pop().unwrap().into_frame()
  }

  /// Whether the innermost frame is a class body.
  pub fn in_class_body(&self) -> bool {
    self.current_frame().kind == FrameKind::Class
  }

  /// Whether the innermost frame is a module's: not in a function or class body.
  pub fn at_module_level(&self) -> bool {
    self.frames.len() == 1
  }

  /// Makes `module` the module whose scope names resolve in, setting the current one aside.
  /// Returns the module that was current. Only the module frame moves, so this is for code
  /// running at module level, or for a call that has hidden its caller's frames.
  pub fn switch_module(&mut self, module: usize) -> usize {
    let previous = self.current_module;
    if module == previous {
      return previous;
    }
    let mut incoming = self.modules.swap_remove(&module).unwrap_or_else(|| {
      Shared::new(Frame {
        kind: FrameKind::Module,
        activation: module as u32,
        ..Frame::default()
      })
    });
    // Code of another module running as part of inferring a definition must not rely on that
    // module's current values either.
    if self.forgetting {
      forget_frame_values(&mut incoming);
    }
    let outgoing = std::mem::replace(&mut self.frames[0], incoming);
    self.modules.insert(previous, outgoing);
    self.current_module = module;
    previous
  }

  fn module_frame(&self, module: usize) -> Option<&Frame> {
    let frame = if module == self.current_module {
      self.frames.first()
    } else {
      self.modules.get(&module)
    };
    frame.map(|frame| &**frame)
  }

  /// Whether a function definition is being inferred; see [`Scope::forget_values`].
  pub fn is_forgetting(&self) -> bool {
    self.forgetting
  }

  /// The type of module-level variable `name` of `module`, if the module has bound it.
  pub fn module_variable(&self, module: usize, name: &str) -> Option<&Ty> {
    self.module_frame(module)?.vars.get(name)
  }

  /// Every module-level variable of `module`, in definition order.
  pub fn module_variables(&self, module: usize) -> IndexMap<String, Ty> {
    self
      .module_frame(module)
      .map(|frame| frame.vars.clone())
      .unwrap_or_default()
  }

  /// Binds module-level variable `name` of `module`.
  pub fn set_module_variable(&mut self, module: usize, name: &str, ty: Ty) {
    let frame = if module == self.current_module {
      self.frames.first_mut()
    } else {
      self.modules.get_mut(&module)
    };
    if let Some(frame) = frame {
      frame.vars.insert(name.to_string(), ty);
    }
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
      Shared::merge(frame, other);
    }
    for ((_, frames, _, _), (_, others, _, _)) in self.hidden.iter_mut().zip(other.hidden) {
      for (frame, other) in frames.iter_mut().zip(others) {
        Shared::merge(frame, other);
      }
    }
    // Shared between copies of the scope until one of them calls or creates a closure.
    if !Rc::ptr_eq(&self.closed, &other.closed) {
      let closed = Rc::make_mut(&mut self.closed);
      for (activation, others) in Rc::unwrap_or_clone(other.closed) {
        match closed.get_mut(&activation) {
          Some(frames) => {
            for (frame, other) in frames.iter_mut().zip(others) {
              Shared::merge(frame, other);
            }
          }
          None => {
            closed.insert(activation, others);
          }
        }
      }
    }
    for (module, other) in other.modules {
      match self.modules.get_mut(&module) {
        Some(frame) => Shared::merge(frame, other),
        // Run on one path only.
        None => {
          self.modules.insert(module, other);
        }
      }
    }
  }

  /// Replaces whatever differs from `other` (a later state of the same path) with `Unknown`.
  pub fn forget_differences(&mut self, other: &Scope) {
    for (frame, other) in self.frames.iter_mut().zip(&other.frames) {
      if frame.same(other) {
        continue;
      }
      let frame: &mut Frame = frame;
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
      if frame.same(before) {
        continue;
      }
      for (name, ty) in &frame.vars {
        if before.vars.get(name) != Some(ty) && !changed.contains(name) {
          changed.push(name.clone());
        }
      }
    }
    changed
  }

  /// Forgets everything about the variables of the current module: used when the checker gives
  /// up part way through a module-level statement and no longer knows what it did.
  pub fn forget_module(&mut self) {
    for ty in self.frames[0].vars.values_mut() {
      *ty = Ty::Unknown;
    }
  }

  /// Forgets the values of the variables a function body can see, keeping their types. Used
  /// when inferring a function definition: the body runs later, when the variables around it
  /// may hold something else. Other modules' variables are forgotten as they come into view.
  pub fn forget_values(&mut self, rebound: &[String]) {
    self.forgetting = true;
    for frame in &mut self.frames {
      forget_frame_values(frame);
    }
    // A module-level name that is bound more than once may be bound to something else of
    // another type altogether (another function, say) by the time the body runs.
    for name in rebound {
      if let Some(ty) = self.frames[0].vars.get_mut(name) {
        *ty = Ty::Unknown;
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

  /// Takes the bindings `names` have in the innermost frame out of it, so the names can be used
  /// for something else for a while (the variables of a comprehension, which are its own).
  /// Put them back with [`Scope::restore_locals`].
  pub fn hide_locals(&mut self, names: &[&str]) -> HiddenLocals {
    let frame = self.current_frame_mut();
    let hidden = names
      .iter()
      .map(|name| HiddenLocal {
        name: name.to_string(),
        value: frame.vars.shift_remove(*name),
        open: frame.open_params.remove(*name),
        closed: frame.closed_params.shift_remove(*name),
        tainted: frame.tainted.remove(*name),
      })
      .collect();
    HiddenLocals(hidden)
  }

  /// Drops whatever the names hold now and puts back what [`Scope::hide_locals`] took out.
  pub fn restore_locals(&mut self, hidden: HiddenLocals) {
    let frame = self.current_frame_mut();
    for local in hidden.0 {
      frame.vars.shift_remove(&local.name);
      frame.open_params.remove(&local.name);
      frame.closed_params.shift_remove(&local.name);
      frame.guarded.retain(|(guarded, _)| *guarded != local.name);
      if let Some(value) = local.value {
        frame.vars.insert(local.name.clone(), value);
      }
      if local.open {
        frame.open_params.insert(local.name.clone());
      }
      if let Some(closed) = local.closed {
        frame.closed_params.insert(local.name.clone(), closed);
      }
      if local.tainted {
        frame.tainted.insert(local.name);
      }
    }
  }

  /// Replaces the type of an existing binding with what this path has learned about it, without
  /// rebinding it.
  pub fn narrow(&mut self, name: &str, ty: Ty) {
    if let Some(slot) = self.lookup_mut(name) {
      *slot = ty;
    }
  }

  /// Walks every value held anywhere in the program state, including by callers whose frames
  /// the current function cannot see. See [`Ty::walk_mut`]. Only frames holding a value for
  /// which `candidate` holds (at any depth) are walked, so the rest stay shared.
  pub fn walk_values_mut(
    &mut self,
    candidate: &impl Fn(&Ty) -> bool,
    visit: &mut impl FnMut(&mut Ty) -> bool,
  ) {
    let holds = |frame: &Shared| frame.vars.values().any(|ty| ty.contains(candidate));
    let mut walk = |frame: &mut Shared| {
      if holds(frame) {
        let frame: &mut Frame = frame;
        for ty in frame.vars.values_mut() {
          ty.walk_mut(visit);
        }
      }
    };
    let hidden = self.hidden.iter_mut().flat_map(|(_, frames, _, _)| frames);
    let modules = self.modules.values_mut();
    self
      .frames
      .iter_mut()
      .chain(hidden)
      .chain(modules)
      .for_each(&mut walk);
    // The closure environments are shared between copies of the scope; take our own copy only
    // if one of them holds something to visit.
    if self.closed.values().flatten().any(holds) {
      Rc::make_mut(&mut self.closed)
        .values_mut()
        .flatten()
        .for_each(&mut walk);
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
    let tainted = self.current_frame().tainted.contains(name);
    let attrs = self.open_duck(name)?;
    let entry = attrs.entry(attr.to_string()).or_insert(DuckAttr {
      ty: Ty::Unknown,
      required: !tainted,
    });
    if !tainted {
      entry.required = true;
    }
    Some(entry.ty.clone())
  }

  /// Records that parameter `name` has been handed to code that may set attributes on it.
  /// Returns whether `name` is a parameter still collecting constraints.
  pub fn taint(&mut self, name: &str) -> bool {
    let open = self.is_open_param(name);
    if open {
      self.current_frame_mut().tainted.insert(name.to_string());
    }
    open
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
      .map(|frame| Frame::clone(frame))
      .collect()
  }

  /// Keeps `frames`, the frames a function run with this activation could see when it ended
  /// (its enclosing functions' and its own), for the functions it defined.
  pub fn close_over(&mut self, activation: u32, frames: Vec<Frame>) {
    let frames = frames.into_iter().map(Shared::new).collect();
    Rc::make_mut(&mut self.closed).insert(activation, frames);
  }

  /// Leaves the scope a function is called from for the one it was defined in: the module
  /// `module`, and above that the frames of the enclosing function's run that defined it
  /// (`home`), either still in progress or as kept by [`Scope::close_over`]. Returns `false`,
  /// changing nothing, if neither is available: the function was defined in a function whose
  /// frames cannot be reached from here. Restore with [`Scope::exit_call`].
  pub fn enter_call(&mut self, module: usize, home: u32, home_is_module: bool) -> bool {
    let live = if module == self.current_module {
      self
        .frames
        .iter()
        .rposition(|frame| frame.kind != FrameKind::Class && frame.activation == home)
    } else {
      None
    };
    let closed = match live {
      Some(_) => None,
      None => self.closed.get(&home).cloned(),
    };
    if live.is_none() && closed.is_none() && !home_is_module {
      return false;
    }
    let keep = live.map_or(1, |index| index + 1);
    let callers = self.frames.split_off(keep);
    let closure = closed.as_ref().map(|_| home);
    self
      .hidden
      .push((keep, callers, self.current_module, closure));
    self.switch_module(module);
    self.frames.extend(closed.unwrap_or_default());
    true
  }

  pub fn exit_call(&mut self) {
    let (keep, callers, module, closure) = self.hidden.pop().expect("exit_call follows enter_call");
    // What the call did to the variables it closes over stays done.
    let closed: Vec<Shared> = self.frames.drain(keep..).collect();
    if let Some(home) = closure {
      Rc::make_mut(&mut self.closed).insert(home, closed);
    }
    self.switch_module(module);
    self.frames.extend(callers);
  }

  /// The module-level state of `module` as it is now, to compare against later.
  pub fn snapshot_module(&self, module: usize) -> Option<ModuleSnapshot> {
    let frame = if module == self.current_module {
      self.frames.first()
    } else {
      self.modules.get(&module)
    };
    frame.cloned().map(ModuleSnapshot)
  }

  /// Forgets every module-level variable of `module` that is not as it was in `snapshot`.
  pub fn forget_module_changes(&mut self, module: usize, snapshot: &ModuleSnapshot) {
    let frame = if module == self.current_module {
      self.frames.first_mut()
    } else {
      self.modules.get_mut(&module)
    };
    let Some(frame) = frame else {
      return;
    };
    if frame.same(&snapshot.0) {
      return;
    }
    let frame: &mut Frame = frame;
    for (name, ty) in frame.vars.iter_mut() {
      if snapshot.0.vars.get(name) != Some(&*ty) {
        *ty = Ty::Unknown;
      }
    }
  }
}

/// Bindings set aside by [`Scope::hide_locals`].
pub struct HiddenLocals(Vec<HiddenLocal>);

struct HiddenLocal {
  name: String,
  value: Option<Ty>,
  open: bool,
  closed: Option<Ty>,
  tainted: bool,
}

/// The module-level state of a module at some point; see [`Scope::snapshot_module`].
pub struct ModuleSnapshot(Shared);
