//! Lexical scopes, including the bookkeeping for parameters whose duck constraints are still
//! being collected.
//!
//! A [`Scope`] is the state of one control-flow path. Branching clones it, each branch updates
//! its own copy, and [`Scope::merge`] joins the copies where the paths meet.

use crate::shared_map::SharedMap;
use crate::hash::HashSet;
use std::rc::Rc;

use crate::hash::IndexMap;

use crate::heap::{Heap, HeldStores, Place};
use crate::ty::{DuckAttr, ITER, ObjId, Ty};

/// What a variable holds, unless it is code (a function, class or module), which a loop or an
/// abandoned piece of work does not change.
fn forget_data(ty: &mut Ty) {
  let code = matches!(ty, Ty::Function { .. } | Ty::Class { .. } | Ty::Module(_));
  if !code {
    *ty = Ty::External;
  }
}

/// Closure environments as the body of the module that made them left them (see
/// [`Scope::keep_made`]): what a module's closures close over when it has been imported.
#[derive(Default)]
pub struct MadeClosures(IndexMap<u32, Closed>);

/// Every closure environment kept, as it was at some point (see [`Scope::snapshot_closed`]).
/// Shared, not copied.
#[derive(Clone)]
pub struct ClosedSnapshot(SharedMap<Closed>);

/// A closure environment as it was at some point: see [`Scope::closed_writes_since`].
#[derive(Debug, Clone, PartialEq)]
pub struct ClosedEnv(Closed);

/// The frame of a function run that has ended, kept for the functions it defined.
#[derive(Debug, Clone, PartialEq)]
struct Closed {
  frame: Shared,
  /// The run of the enclosing function, if it was defined in one.
  parent: Option<u32>,
  /// The names a function defined in the run, or one inside it, declares `nonlocal`. The run is
  /// over, so an assignment in one of those is all that binds a variable of it again (7.13):
  /// any other holds what it did, whatever runs.
  rebound: Rc<[String]>,
}

impl Closed {
  fn rebinds(&self, name: &str) -> bool {
    self.rebound.iter().any(|rebound| rebound == name)
  }

  /// Whether a variable of this environment is not as it was in `then`, the same one earlier.
  /// That code not followed was given what a variable holds (see `Frame::volatile`) says what
  /// becomes of a value the variable is given later: nothing, where it is given none.
  fn changed_since(&self, then: &Closed) -> bool {
    if self.frame.same(&then.frame) || self.frame == then.frame {
      return false;
    }
    if self.frame.volatile == then.frame.volatile {
      return true;
    }
    let noted = |closed: &Closed| {
      let volatile = closed.frame.volatile.iter();
      let noted = volatile.filter(|(name, _)| self.rebinds(name));
      noted.map(|(name, rebound)| (name.clone(), *rebound)).collect::<IndexMap<String, bool>>()
    };
    if noted(self) != noted(then) {
      return true;
    }
    let mut now = Frame::clone(&self.frame);
    now.volatile = then.frame.volatile.clone();
    now != *then.frame
  }
}

/// Whether forgetting what the variables of `frame` hold other than code changes nothing, in a
/// frame without parameters. Such a frame is left as it is, not copied: a copy would be equal,
/// and a join treats equal frames without parameters as the same frame (see [`Shared::merge`]).
fn keeps_data(frame: &Frame) -> bool {
  frame.open_params.is_empty()
    && frame.closed_params.is_empty()
    && frame.vars.values().all(|ty| {
      matches!(
        ty,
        Ty::External | Ty::Function { .. } | Ty::Class { .. } | Ty::Module(_)
      )
    })
}

/// The names in `a` or in `b`.
fn either(a: &[String], b: &[String]) -> Rc<[String]> {
  let mut names: Vec<String> = a.iter().chain(b).cloned().collect();
  names.sort_unstable();
  names.dedup();
  names.into()
}

/// A class `isinstance` was asked of that is not one of the project's, or not known yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestedClass {
  /// One of the standard library, or a builtin one.
  Library(crate::ty::StubRef),
  /// What the module binds under the name, once, further on than has run: a class's own name in its
  /// methods.
  Later(String),
}

/// Forgets what the variables of `frame` hold, other than code.
fn forget_frame_data(frame: &mut Shared) {
  if !keeps_data(frame) {
    frame.vars.values_mut().for_each(forget_data);
  }
}

/// A module's frame whose values were forgotten, by [`forget_module_values`].
struct ForgottenFrame {
  before: Shared,
  steady: std::sync::Arc<[String]>,
  after: Shared,
}

/// How many of those are kept for each module: a function is gone through with and without the values
/// of its module that do not change, and other modules' without.
const FORGOTTEN_KEPT: usize = 4;

thread_local! {
  static FORGOTTEN_FRAMES: std::cell::RefCell<crate::hash::HashMap<u32, Vec<ForgottenFrame>>> =
    Default::default();
}

/// [`forget_frame_values`], of a module's frame: done once for each state of it, however many
/// functions are then gone through from that state.
fn forget_module_values(frame: &mut Shared, steady: &std::sync::Arc<[String]>) {
  let known = FORGOTTEN_FRAMES.with(|known| {
    let known = known.borrow();
    let known = known.get(&frame.activation)?;
    let same = |known: &&ForgottenFrame| {
      known.before.same(frame) && (std::sync::Arc::ptr_eq(&known.steady, steady) || known.steady == *steady)
    };
    known.iter().find(same).map(|known| known.after.clone())
  });
  if let Some(after) = known {
    *frame = after;
    return;
  }
  let before = frame.clone();
  forget_frame_values(frame, steady);
  FORGOTTEN_FRAMES.with(|known| {
    let mut known = known.borrow_mut();
    let known = known.entry(frame.activation).or_default();
    if known.len() == FORGOTTEN_KEPT {
      known.remove(0);
    }
    known.push(ForgottenFrame {
      before,
      steady: steady.clone(),
      after: frame.clone(),
    });
  });
}

/// Forgets the values of a frame's variables but those of `steady`, sorted, keeping their types. A frame with no values
/// to forget is left as it is, and not copied if shared.
fn forget_frame_values(frame: &mut Shared, steady: &[String]) {
  // What the names held then is not what they hold when a body runs.
  if !frame.class_tests.is_empty() {
    frame.class_tests.clear();
  }
  if !frame.not_none.is_empty() {
    frame.not_none.clear();
  }
  if !frame.stub_tests.is_empty() {
    frame.stub_tests.clear();
  }
  let forgotten: Vec<(usize, Ty)> = frame
    .vars
    .iter()
    .enumerate()
    .filter_map(|(index, (name, ty))| {
      // Bound once to a value that cannot change: it is what a body will see.
      if constant(ty) && steady.binary_search_by(|steady| (**steady).cmp(&**name)).is_ok() && !frame.volatile.contains_key(&**name) {
        return None;
      }
      let forgotten = ty.forgotten();
      (forgotten != *ty).then_some((index, forgotten))
    })
    .collect();
  if forgotten.is_empty() {
    return;
  }
  let vars = &mut frame.vars;
  for (index, ty) in forgotten {
    vars[index] = ty;
  }
}

/// Whether `ty` is a value no operation changes: a number, string, `bool`, `None`, or a tuple
/// of such, or one of several of these.
fn constant(ty: &Ty) -> bool {
  match ty {
    Ty::Int(_) | Ty::Float(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::Bool(_) | Ty::None => true,
    Ty::Tuple(items) => items.iter().all(constant),
    Ty::Union(members) => members.iter().all(constant),
    _ => false,
  }
}

/// Whether [`Scope::open_duck`] can take a parameter holding `ty` as a duck.
fn could_be_duck(ty: &Ty) -> bool {
  match ty {
    Ty::External | Ty::Duck(_) => true,
    Ty::Union(members) => matches!(
      &members[..],
      [Ty::None, Ty::Duck(_)] | [Ty::Duck(_), Ty::None]
    ),
    _ => false,
  }
}

/// Why a path that meets another at a join may not have bound a name the other bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
  /// The path took another way through the code: another branch of an `if`, or past it. The
  /// number is how deep in conditions the join is.
  Ordinary(u32),
  /// The path left part way through a block, by an exception, or a block that may not run
  /// did not (a generator expression not gone through).
  Elsewhere,
  /// The path is the one into the loop with this number, or past it without an iteration.
  Loop(u32),
}

/// Why a name is not bound on one path to this point: every turn the path took that it would
/// not have taken to find the name bound.
#[derive(Debug, Default, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reasons {
  /// It took another way at a join this deep in conditions, or at several, the shallowest.
  pub ordinary: Option<u32>,
  pub elsewhere: bool,
  /// The loops it went into for the first time, or past without an iteration. Sorted.
  pub loops: Vec<u32>,
}

impl Reasons {
  fn of(cause: Cause) -> Reasons {
    let mut reasons = Reasons::default();
    reasons.add(cause);
    reasons
  }

  /// Adds `cause`; whether that changed anything.
  fn add(&mut self, cause: Cause) -> bool {
    match cause {
      Cause::Ordinary(depth) => {
        let joined = Some(self.ordinary.map_or(depth, |was| was.min(depth)));
        std::mem::replace(&mut self.ordinary, joined) != joined
      }
      Cause::Elsewhere => !std::mem::replace(&mut self.elsewhere, true),
      Cause::Loop(id) => match self.loops.binary_search(&id) {
        Ok(_) => false,
        Err(at) => {
          self.loops.insert(at, id);
          true
        }
      },
    }
  }

  /// Every reason of these is also one of `other`'s: a path for `other` is no more likely.
  fn within(&self, other: &Reasons) -> bool {
    (self.ordinary.is_none()
      || other
        .ordinary
        .is_some_and(|depth| Some(depth) <= self.ordinary))
      && (!self.elsewhere || other.elsewhere)
      && self.loops.iter().all(|id| other.loops.contains(id))
  }
}

/// The paths to this point on which a name bound on others is not bound, by the reasons for
/// each. Only the paths with the fewest reasons are kept: a path for more reasons is no more
/// likely than one for some of them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Unbound {
  pub paths: Vec<Reasons>,
}

/// Beyond this many kinds of path, the rest are not kept: they matter only for warnings.
const MAX_UNBOUND_PATHS: usize = 8;

impl Unbound {
  fn of(cause: Cause) -> Unbound {
    Unbound {
      paths: vec![Reasons::of(cause)],
    }
  }

  /// The same paths, each having also turned for `cause`. Kept as they are where that adds
  /// nothing: they are already as few as they can be.
  fn with(&self, cause: Cause) -> Unbound {
    let mut with = self.clone();
    let mut changed = false;
    for path in &mut with.paths {
      changed |= path.add(cause);
    }
    if changed {
      with.normalize();
    }
    with
  }

  fn union(&mut self, other: Unbound) {
    self.paths.extend(other.paths);
    self.normalize();
  }

  fn normalize(&mut self) {
    if self.paths.len() > 1 {
      self.paths.sort();
      self.paths.dedup();
      let paths = &self.paths;
      let covered: Vec<bool> = paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
          paths
            .iter()
            .enumerate()
            .any(|(other, fewer)| other != index && fewer != path && fewer.within(path))
        })
        .collect();
      let mut covered = covered.into_iter();
      self.paths.retain(|_| !covered.next().unwrap_or(false));
    }
    self.paths.truncate(MAX_UNBOUND_PATHS);
  }
}

/// Whether a frame binds a name, on every path to this point or some.
#[derive(PartialEq)]
enum Binding<'a> {
  Absent,
  Bound,
  Maybe(&'a Unbound),
}

impl Frame {
  /// The names bound on some of the paths to this point and not on others.
  pub fn maybe_unbound(&self) -> Vec<Name> {
    self
      .vars
      .keys()
      .filter(|name| self.unbound.contains_key(*name))
      .cloned()
      .collect()
  }
}

fn binding<'a>(frame: &'a Frame, name: &str) -> Binding<'a> {
  match (frame.vars.contains_key(name), frame.unbound.get(name)) {
    (false, _) => Binding::Absent,
    (true, None) => Binding::Bound,
    (true, Some(paths)) => Binding::Maybe(paths),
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

/// A name a frame binds: shared, so that copying a frame copies no text.
pub type Name = Rc<str>;

/// Sets `name` in `vars` to `ty`. A name not there yet is made into a [`Name`]; one that is
/// keeps its own, and its place.
pub fn set_var(vars: &mut IndexMap<Name, Ty>, name: &str, ty: Ty) {
  match vars.get_mut(name) {
    Some(slot) => *slot = ty,
    None => {
      vars.insert(name.into(), ty);
    }
  }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Frame {
  pub vars: IndexMap<Name, Ty>,
  pub kind: FrameKind,
  /// Identifies one run of a function body, so a function defined during it can find this
  /// frame again when called. Copies of the frame on other paths share it.
  pub activation: u32,
  /// The run of the function this one was defined in, if it was defined in one: where the
  /// names its body does not bind are found.
  pub parent: Option<u32>,
  /// Parameters of the function being defined whose constraints may still grow. Their entry in
  /// `vars` is the constraint collected on this path so far.
  open_params: HashSet<String>,
  /// Final constraint of a parameter that was rebound in the body (its entry in `vars` now
  /// describes the new value, not the parameter).
  closed_params: IndexMap<String, Ty>,
  /// `(name, attr)` pairs this path has tested for (e.g. `hasattr(name, "attr")`), so reading
  /// them places no requirement on callers.
  guarded: HashSet<(String, String)>,
  /// `(name, class)` pairs where variable `name` holds a string this path has found, with
  /// `hasattr(class, name)` false, not to be an attribute of class `class`: a value
  /// `setattr(class, name, value)` then puts there adds an attribute and replaces none.
  lacking: HashSet<(String, usize)>,
  /// Variables holding a string this path took from iterating a class's `__dict__`, a name that
  /// class itself defines: by the variable, each class of the standard library it may be the
  /// `__dict__` of (as [`Ty::Stub`]s).
  named_from: IndexMap<String, Vec<Ty>>,
  /// Variables a test narrowed, on this path, to what their annotations say they are not (`x is
  /// None` with `x: C`), with what each held before. Taken on trust, an annotation says no run
  /// takes this path with them: where the path joins another, what it gives them is what they
  /// held before the test.
  contrary: IndexMap<String, Ty>,
  /// Parameters this path has gone through to the end (a loop that does not stop early,
  /// `list(p)`, unpacking): an iterator given for one has nothing more to give (data model,
  /// "Iterator Types"). On some path to this point.
  gone_through: HashSet<String>,
  /// Names holding what a test gave on this path (`ok = x is not None`), by the name: the
  /// module and the test, and the names it reads. While neither the name nor any of those is
  /// bound again, the name is true exactly where the test was, so testing it narrows as the
  /// test would.
  held_tests: IndexMap<String, HeldTest>,
  /// What `isinstance` tests on this path found of the object each name holds, by the name:
  /// classes of the project it is an object of (`true`) or not (`false`). `isinstance` answers
  /// from the object's class, so while the name is not bound again, it answers the same for it
  /// (see `TyCheck::instance_of_by_tests`).
  class_tests: IndexMap<String, Vec<(usize, bool)>>,
  /// The same for a class that is not one of the project's, or not yet: the last it was found to be an
  /// object of.
  stub_tests: IndexMap<String, TestedClass>,
  /// Names holding what is not known, but which a test on this path found not to be `None`: while
  /// the name is not bound again, asking it whether it is gives the same (6.10.3).
  not_none: Vec<Name>,
  /// Loop variables standing for the elements of a parameter, by the parameter they come
  /// from. While its loop is being inferred, such a variable collects constraints as a
  /// parameter does; they become what the parameter's elements must provide.
  elements: IndexMap<String, String>,
  /// Loop variables in `elements` of a loop that may stop before the last element: what they
  /// collect is not required of the parameter's elements.
  stops_early: HashSet<String>,
  /// Variables holding a parameter that is still collecting constraints, by the parameter
  /// (`q = p`): reading one reads the parameter, and what the body does through it, it does
  /// to the parameter. Its own entry in `vars` is not looked at while it is one.
  aliases: IndexMap<String, String>,
  /// Parameters that have been handed to code that may set attributes on them. What the body
  /// reads from one afterwards may have been put there by that code, so it is not required of
  /// the caller.
  tainted: HashSet<String>,
  /// Names declared `global` or `nonlocal` in this body.
  declared: IndexMap<String, Declared>,
  /// Names in this frame that code we do not evaluate can reach at any time, so what they hold
  /// is never known for long. `true` when that code may also rebind the name.
  volatile: IndexMap<String, bool>,
  /// Names in `vars` that some path to this point did not bind, and why. A name not in `vars`
  /// at all is bound on no path.
  pub unbound: IndexMap<Name, Unbound>,
  /// Names a `del` unbound on some path to this point.
  pub deleted: HashSet<String>,
  /// Some path to this point went through a block that ended in a call that is not
  /// followed, and may never return.
  pub through_unfollowed_end: bool,
  /// For a class body, the names it binds anywhere.
  class_locals: HashSet<String>,
}

/// A test a name holds what it gave: see `Frame::held_tests`.
#[derive(Debug, Clone, PartialEq)]
pub struct HeldTest {
  pub module: usize,
  pub test: hir::ExprId,
  pub reads: Vec<String>,
}

impl Frame {
  /// `name` is bound again, or unbound: it no longer holds a test, nor does anything that
  /// held one reading it.
  fn forget_held(&mut self, name: &str) {
    if !self.held_tests.is_empty() {
      self.held_tests.retain(|held, test| held != name && !test.reads.iter().any(|read| read == name));
    }
    if !self.class_tests.is_empty() {
      self.class_tests.shift_remove(name);
    }
    if !self.not_none.is_empty() {
      self.not_none.retain(|held| **held != *name);
    }
    if !self.stub_tests.is_empty() {
      self.stub_tests.shift_remove(name);
    }
  }

  /// Whether `other` is equal to this one, with its variables bound in the same order: a
  /// cheaper test than `==` when it fails, as it mostly does on a large frame. What tests found not
  /// to be `None` may differ: [`Shared::merge`] joins that by itself.
  fn alike(&self, other: &Frame) -> bool {
    let Frame {
      vars,
      kind,
      activation,
      parent,
      open_params,
      closed_params,
      guarded,
      lacking,
      named_from,
      contrary,
      gone_through,
      held_tests,
      class_tests,
      stub_tests,
      not_none: _,
      elements,
      stops_early,
      aliases,
      tainted,
      declared,
      volatile,
      unbound,
      deleted,
      through_unfollowed_end,
      class_locals,
    } = self;
    *kind == other.kind
      && *activation == other.activation
      && *parent == other.parent
      && *through_unfollowed_end == other.through_unfollowed_end
      && vars.len() == other.vars.len()
      && vars.iter().eq(other.vars.iter())
      && *open_params == other.open_params
      && *closed_params == other.closed_params
      && *guarded == other.guarded
      && *lacking == other.lacking
      && *named_from == other.named_from
      && *contrary == other.contrary
      && *gone_through == other.gone_through
      && *held_tests == other.held_tests
      && *class_tests == other.class_tests
      && *stub_tests == other.stub_tests
      && *elements == other.elements
      && *stops_early == other.stops_early
      && *aliases == other.aliases
      && *tainted == other.tainted
      && *declared == other.declared
      && *volatile == other.volatile
      && *unbound == other.unbound
      && *deleted == other.deleted
      && *class_locals == other.class_locals
  }

  /// The frame of a class body that binds `locals`.
  pub fn class(locals: &[String]) -> Self {
    Frame {
      kind: FrameKind::Class,
      class_locals: locals.iter().cloned().collect(),
      ..Frame::default()
    }
  }

  /// Frame for inferring a function definition: every parameter starts unconstrained.
  pub fn for_definition<'a>(params: impl Iterator<Item = &'a str>) -> Self {
    let mut frame = Frame::default();
    for name in params {
      frame.vars.insert(name.into(), Ty::External);
      frame.open_params.insert(name.to_string());
    }
    frame
  }

  /// What `isinstance` tests found of the object parameter `name` is given (see
  /// `Frame::class_tests`).
  pub fn set_class_tests(&mut self, name: &str, found: Vec<(usize, bool)>) {
    self.class_tests.insert(name.to_string(), found);
  }

  /// Has parameter `name` hold `value`: what the body does with it says nothing of what it needs.
  pub fn hold(&mut self, name: &str, value: Ty) {
    self.open_params.remove(name);
    self.vars.insert(name.into(), value);
  }

  /// The constraint this path has collected for parameter `name`, including what the loops
  /// still being inferred require of its elements.
  pub fn param_constraint(&self, name: &str) -> Ty {
    let mut constraint = self
      .closed_params
      .get(name)
      .or_else(|| self.vars.get(name))
      .cloned()
      .unwrap_or(Ty::External);
    for (element, of) in &self.elements {
      if of == name && !self.stops_early.contains(element) {
        constraint = constraint.requiring_elements(&self.param_constraint(element));
      }
    }
    constraint
  }

  fn is_param(&self, name: &str) -> bool {
    self.open_params.contains(name) || self.closed_params.contains_key(name)
  }

  /// Whether this is the frame of the function run `activation`.
  fn is_run(&self, activation: u32) -> bool {
    self.kind != FrameKind::Class && self.activation == activation
  }

  /// The parameter `name` stands for, if it is another name for one.
  fn aliased<'a>(&'a self, name: &'a str) -> &'a str {
    self.aliases.get(name).map_or(name, String::as_str)
  }

  /// `name` is no longer another name for a parameter: it holds what the parameter held.
  fn unalias(&mut self, name: &str) {
    if let Some(param) = self.aliases.shift_remove(name) {
      let held = self.vars.get(param.as_str()).cloned().unwrap_or(Ty::External);
      self.vars.insert(name.into(), held);
    }
  }

  /// Every other name for `param` stops being one, holding what the parameter holds now.
  fn unalias_all(&mut self, param: &str) {
    let names: Vec<String> = self
      .aliases
      .iter()
      .filter(|(_, target)| *target == param)
      .map(|(name, _)| name.clone())
      .collect();
    for name in names {
      self.unalias(&name);
    }
  }

  fn lacks(&self, name: &str, class: usize) -> bool {
    self.lacking.contains(&(name.to_string(), class))
  }

  fn is_guarded(&self, name: &str, attr: &str) -> bool {
    self.guarded.contains(&(name.to_string(), attr.to_string()))
      || self
        .guarded
        .contains(&(name.to_string(), ANY_ATTR.to_string()))
  }

  /// Joins the state of another path into this one. Returns the values of variables whose
  /// objects the joined type no longer names (because the other path had something unknown
  /// there): they are still held, but under a type that no longer says so.
  ///
  /// Joining a frame without parameters with one equal to it ([`Frame::alike`]) must change
  /// nothing, in the frame or the store, and lose nothing: [`Shared::merge`] skips such joins,
  /// and [`Scope::forget_all_data`] leaves such frames uncopied on that account. Keep it so
  /// when changing this.
  ///
  /// The other frame is only read, so a frame other copies of the scope still share need not
  /// be copied to join it.
  pub fn merge(&mut self, other: &Frame, heap: &mut Heap, cause: Cause) -> Vec<Ty> {
    let mut lost = Vec::new();
    let unaliased: Frame;
    let mut other = other;
    // Another name for a parameter on both paths stays one; on one only, it is a variable
    // holding what the parameter held there.
    if self.aliases != other.aliases {
      let differs = |this: &Frame, that: &Frame| -> Vec<String> {
        this
          .aliases
          .iter()
          .filter(|(name, param)| that.aliases.get(*name) != Some(param))
          .map(|(name, _)| name.clone())
          .collect()
      };
      for name in differs(self, other) {
        self.unalias(&name);
      }
      let names = differs(other, self);
      if !names.is_empty() {
        let mut copy = other.clone();
        for name in names {
          copy.unalias(&name);
        }
        unaliased = copy;
        other = &unaliased;
      }
    }
    self.through_unfollowed_end |= other.through_unfollowed_end;
    if !other.deleted.is_subset(&self.deleted) {
      self.deleted.extend(other.deleted.iter().cloned());
    }
    // A name bound on some paths of one side and none or not all of the other's. Only a
    // function's variables are checked for being read unbound, and a class has as attributes
    // only what its body bound.
    if self.kind != FrameKind::Module {
      // A name bound on some paths of one side and none or not all of the other's.
      // A name both sides bind alike stays as it is.
      let differs = |name: &Name| binding(self, name) != binding(other, name);
      // Paths from one fork that bound the same names did so in the same order, mostly.
      let same_names = self.vars.keys().eq(other.vars.keys());
      let mut names: Vec<Name> = Vec::new();
      // Told without looking up any of them, where they are the same.
      if !(same_names && self.unbound.iter().eq(other.unbound.iter())) {
        names.extend(self.unbound.keys().filter(|name| differs(name)).cloned());
        names.extend(other.unbound.keys().filter(|name| differs(name)).cloned());
      }
      if !same_names {
        names.extend(
          self
            .vars
            .keys()
            .filter(|name| !other.vars.contains_key(*name))
            .cloned(),
        );
        names.extend(
          other
            .vars
            .keys()
            .filter(|name| !self.vars.contains_key(*name))
            .cloned(),
        );
      }
      names.sort_unstable();
      names.dedup();
      for name in names {
        let mine = binding(self, &name);
        let theirs = binding(other, &name);
        // A side's paths without the name are why it is unbound there; they also took this
        // side's way. That is part of why if the other side certainly binds it, or, at a branch,
        // binds it on other paths: not if the two sides do the same with it. At a loop, this
        // side is the way into it, or past it with no iteration, and the other the end of an
        // iteration: that the paths of an iteration differ makes the way in one of the reasons.
        let side = |this: &Binding, that: &Binding, entry: bool| match (this, that) {
          (Binding::Absent, _) => Some(Unbound::of(cause)),
          (Binding::Bound, _) => None,
          (Binding::Maybe(paths), Binding::Bound) => Some(paths.with(cause)),
          (Binding::Maybe(paths), Binding::Maybe(others))
            if (matches!(cause, Cause::Ordinary(_)) || entry) && paths != others =>
          {
            Some(paths.with(cause))
          }
          (Binding::Maybe(paths), Binding::Absent) if matches!(cause, Cause::Ordinary(_)) => {
            Some(paths.with(cause))
          }
          (Binding::Maybe(paths), _) => Some((*paths).clone()),
        };
        let entry = matches!(cause, Cause::Loop(_));
        let joined = match (side(&mine, &theirs, entry), side(&theirs, &mine, false)) {
          _ if matches!((&mine, &theirs), (Binding::Absent, Binding::Absent)) => None,
          (Some(mut a), Some(b)) => {
            a.union(b);
            Some(a)
          }
          (a, b) => a.or(b),
        };
        match joined {
          Some(joined) => {
            self.unbound.insert(name, joined);
          }
          None => {
            self.unbound.shift_remove(&name);
          }
        }
      }
    }
    // Parameter constraints first, while both sides still say what each path required.
    let no_params = |frame: &Frame| frame.open_params.is_empty() && frame.closed_params.is_empty();
    let params: Vec<Name> = match no_params(self) && no_params(other) {
      true => Vec::new(),
      false => self
        .vars
        .keys()
        .filter(|name| self.is_param(name) || other.is_param(name))
        .cloned()
        .collect(),
    };
    let mut closed = IndexMap::default();
    for name in &params {
      let constraint = self
        .param_constraint(name)
        .join_constraint(&other.param_constraint(name));
      let still_open = self.open_params.contains(&**name) && other.open_params.contains(&**name);
      if still_open {
        self.vars.insert(name.clone(), constraint);
      } else {
        // Rebound on at least one path: the variable no longer stands for the parameter.
        let value = match (self.vars.get(name), other.vars.get(name)) {
          (Some(a), Some(b)) => {
            let mut joined = a.join(b);
            heap.compact(&mut joined);
            joined
          }
          _ => Ty::External,
        };
        self.vars.insert(name.clone(), value);
        self.open_params.remove(&**name);
        closed.insert(name.to_string(), constraint);
      }
    }
    self.closed_params = closed;

    // A path only an untrue annotation takes gives what the name held before the test.
    for (name, before) in &self.contrary {
      if !other.contrary.contains_key(name)
        && let Some(held) = self.vars.get_mut(name.as_str())
      {
        *held = before.clone();
      }
    }
    for (at, (name, ty)) in other.vars.iter().enumerate() {
      // Mostly it is the same on both paths, and at the same place.
      if other.contrary.is_empty() && self.vars.get_index(at) == Some((name, ty)) {
        continue;
      }
      if params.contains(name) {
        continue;
      }
      let ty = match other.contrary.get(&**name) {
        Some(before) if !self.contrary.contains_key(&**name) => before,
        _ => ty,
      };
      let joined = match self.vars.get(name) {
        Some(existing) if existing == ty => continue,
        Some(existing) => {
          let mut joined = existing.join(ty);
          heap.compact(&mut joined);
          if heap.loses(&[existing, ty], &joined) {
            lost.push(existing.clone());
            lost.push(ty.clone());
          }
          joined
        }
        None => ty.clone(),
      };
      // An existing name keeps its place.
      match self.vars.get_mut(name) {
        Some(existing) => *existing = joined,
        None => {
          self.vars.insert(name.clone(), joined);
        }
      }
    }

    self.guarded.retain(|guard| other.guarded.contains(guard));
    self.lacking.retain(|fact| other.lacking.contains(fact));
    // From any of the classes either path took the name from; from where, not known, if one did
    // not.
    self.named_from.retain(|name, _| other.named_from.contains_key(name));
    self.contrary.retain(|name, _| other.contrary.contains_key(name));
    self.gone_through.extend(other.gone_through.iter().cloned());
    // Held on both paths, the same test.
    self.held_tests.retain(|name, held| other.held_tests.get(name) == Some(held));
    // Found on both paths.
    if !self.class_tests.is_empty() {
      self.class_tests.retain(|name, found| {
        let Some(theirs) = other.class_tests.get(name) else {
          return false;
        };
        found.retain(|fact| theirs.contains(fact));
        !found.is_empty()
      });
    }
    if !self.not_none.is_empty() {
      self.not_none.retain(|name| other.not_none.contains(name));
    }
    if !self.stub_tests.is_empty() {
      self.stub_tests.retain(|name, found| other.stub_tests.get(name) == Some(found));
    }
    for (name, classes) in self.named_from.iter_mut() {
      for class in &other.named_from[name] {
        if !classes.contains(class) {
          classes.push(class.clone());
        }
      }
    }
    // What the other side has wins, as if extended with it; copied only where it differs.
    for (name, declared) in &other.declared {
      if self.declared.get(name) != Some(declared) {
        self.declared.insert(name.clone(), *declared);
      }
    }
    for name in &other.tainted {
      if !self.tainted.contains(name) {
        self.tainted.insert(name.clone());
      }
    }
    for (element, of) in &other.elements {
      if self.elements.get(element) != Some(of) {
        self.elements.insert(element.clone(), of.clone());
      }
    }
    for name in &other.stops_early {
      if !self.stops_early.contains(name) {
        self.stops_early.insert(name.clone());
      }
    }
    for (name, rebound) in &other.volatile {
      match self.volatile.get_mut(name) {
        Some(kept) => *kept |= rebound,
        None => {
          self.volatile.insert(name.clone(), *rebound);
        }
      }
    }
    lost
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
  fn merge(&mut self, other: Shared, heap: &mut Heap, cause: Cause) -> Vec<Ty> {
    if self.same(&other) {
      return Vec::new();
    }
    // Joining a frame with another just like it leaves it as it is, unless it has parameters:
    // what a parameter must provide is worked out afresh at each join. Often the two are
    // copies made by something that then changed neither.
    if self.open_params.is_empty() && self.closed_params.is_empty() && self.alike(&other) {
      if self.not_none.iter().any(|name| !other.not_none.contains(name)) {
        self.not_none.retain(|name| other.not_none.contains(name));
      }
      return Vec::new();
    }
    Frame::merge(self, &other, heap, cause)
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

/// The frame of the run `activation` while it lasts: among the visible `frames`, or else among those a
/// call being evaluated has hidden, innermost first.
fn running_frame_mut<'a>(
  frames: &'a mut [Shared],
  hidden: &'a mut [Rc<Hidden>],
  activation: u32,
) -> Option<&'a mut Shared> {
  if let Some(frame) = frames.iter_mut().rfind(|frame| frame.is_run(activation)) {
    return Some(frame);
  }
  let (at, index) = hidden.iter().enumerate().rev().find_map(|(at, hidden)| {
    let index = hidden.frames.iter().rposition(|frame| frame.is_run(activation))?;
    Some((at, index))
  })?;
  Some(&mut Rc::make_mut(&mut hidden[at]).frames[index])
}

/// The module frames of a path, by module index. A copy shares its groups of frames with
/// the original until one of them changes one, so copying a path's state does not cost more
/// the more modules the project has.
#[derive(Debug, Clone, Default)]
struct ModuleFrames {
  groups: Vec<Rc<Vec<Option<Shared>>>>,
}

/// How many modules share a group.
const MODULE_GROUP: usize = 32;

impl ModuleFrames {
  fn get(&self, module: usize) -> Option<&Shared> {
    self
      .groups
      .get(module / MODULE_GROUP)?
      .get(module % MODULE_GROUP)?
      .as_ref()
  }

  fn get_mut(&mut self, module: usize) -> Option<&mut Shared> {
    // Looked for first: making a group this copy's own is the costly part.
    self.get(module)?;
    Rc::make_mut(&mut self.groups[module / MODULE_GROUP])[module % MODULE_GROUP].as_mut()
  }

  fn take(&mut self, module: usize) -> Option<Shared> {
    self.get(module)?;
    Rc::make_mut(&mut self.groups[module / MODULE_GROUP])[module % MODULE_GROUP].take()
  }

  fn insert(&mut self, module: usize, frame: Shared) {
    let group = module / MODULE_GROUP;
    while self.groups.len() <= group {
      self.groups.push(Rc::new(vec![None; MODULE_GROUP]));
    }
    Rc::make_mut(&mut self.groups[group])[module % MODULE_GROUP] = Some(frame);
  }

  /// The modules this has a frame for and `other` does not. Groups the two share are not
  /// looked into.
  fn missing_from(&self, other: &ModuleFrames) -> Vec<usize> {
    let mut missing = Vec::new();
    for (index, group) in self.groups.iter().enumerate() {
      let theirs = other.groups.get(index);
      if theirs.is_some_and(|theirs| Rc::ptr_eq(group, theirs)) {
        continue;
      }
      for (offset, frame) in group.iter().enumerate() {
        let absent = theirs.is_none_or(|theirs| theirs[offset].is_none());
        if frame.is_some() && absent {
          missing.push(index * MODULE_GROUP + offset);
        }
      }
    }
    missing
  }

  /// Applies `change` to each frame `wanted` picks, making only the groups that have one this
  /// copy's own.
  fn for_each_mut(&mut self, wanted: impl Fn(&Shared) -> bool, change: impl Fn(&mut Shared)) {
    for group in &mut self.groups {
      if group.iter().flatten().any(&wanted) {
        for frame in Rc::make_mut(group).iter_mut().flatten() {
          if wanted(frame) {
            change(frame);
          }
        }
      }
    }
  }

  fn values(&self) -> impl Iterator<Item = &Shared> {
    self.groups.iter().flat_map(|group| group.iter().flatten())
  }

  /// The frames of `other` that are not the very frames this one has.
  fn differing(&self, other: ModuleFrames) -> Vec<(usize, Shared)> {
    let mut found = Vec::new();
    for (index, group) in other.groups.into_iter().enumerate() {
      if self
        .groups
        .get(index)
        .is_some_and(|mine| Rc::ptr_eq(mine, &group))
      {
        continue;
      }
      for (offset, frame) in group.iter().enumerate() {
        let module = index * MODULE_GROUP + offset;
        if let Some(frame) = frame
          && !self.get(module).is_some_and(|mine| mine.same(frame))
        {
          found.push((module, frame.clone()));
        }
      }
    }
    found
  }
}

impl PartialEq for ModuleFrames {
  fn eq(&self, other: &ModuleFrames) -> bool {
    self.groups.len() == other.groups.len()
      && self
        .groups
        .iter()
        .zip(&other.groups)
        .all(|(a, b)| Rc::ptr_eq(a, b) || a == b)
  }
}

/// What a call being evaluated has hidden of where it was made (see [`Scope::enter_call`]).
#[derive(Debug, Clone, PartialEq)]
struct Hidden {
  /// How many frames stayed visible.
  keep: usize,
  /// The frames above those.
  frames: Vec<Shared>,
  module: usize,
  /// The runs around the function called that were not among the visible ones, outermost first: ended,
  /// or hidden by an earlier call, at that place of [`Scope::hidden`] and of its frames.
  ended: Vec<(u32, Option<(usize, usize)>)>,
}

#[derive(Debug, Clone)]
pub struct Scope {
  /// The frames names resolve in, outermost first. `frames[0]` is the module scope.
  frames: Vec<Shared>,
  /// Frames of callers that the function being evaluated cannot see. They are still part of the
  /// program state: an object they hold may be changed by the callee. Mostly it changes none, so
  /// copies of the scope share them.
  hidden: Vec<Rc<Hidden>>,
  /// The module `frames[0]` belongs to.
  current_module: usize,
  /// The module scope of every other module that has been run. A module's frame has the
  /// module's index as its activation.
  modules: ModuleFrames,
  /// The frames of function runs that have ended but that functions defined in them still
  /// refer to, by activation: the variables a closure closes over, which it can still change.
  closed: SharedMap<Closed>,
  /// How many of them are of runs inside each run, by the activation of that one.
  closed_within: SharedMap<u32>,
  /// Closure environments created or possibly changed since [`Scope::take_touched`], in
  /// order, each once.
  touched: Vec<u32>,
  /// Values whose objects a join stopped naming; see [`Frame::merge`]. For whoever owns the
  /// scope to forget, with [`Scope::take_lost`].
  lost: Vec<Ty>,
  /// A function definition is being inferred: the values of the variables around it are not
  /// to be relied on. See [`Scope::forget_values`].
  forgetting: bool,
  /// How many `except` handlers were running where the function whose body this is was
  /// defined: those do not run when the body does (see `Raising::handling`).
  pub handling_floor: u32,
  /// What every mutable object on this path holds.
  pub heap: Heap,
  /// Attributes written on classes of the project since they were made, on this path, by
  /// class and name: what the class holds there, over what its body gave it.
  class_attrs: Rc<std::collections::BTreeMap<(usize, String), Ty>>,
  /// For each attribute in `class_attrs`, what the class gave under the name before this path
  /// first wrote it (`None` if nothing): what a path that did not write it still has, where
  /// the two meet. Not part of the state.
  class_attr_before: Rc<std::collections::BTreeMap<(usize, String), Option<Ty>>>,
  /// The dicts, sets and lists a loop is going through whose size this path changed since the
  /// loop's step began, by object: where (module and place), and whether it certainly did.
  /// Kept with the state rather than in a frame, since a function the loop calls may do it.
  resized: Rc<std::collections::BTreeMap<ObjId, Vec<Resized>>>,
}

/// A change of size of a collection a loop is going through (see `Scope::resized`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resized {
  pub module: usize,
  pub at: diagnostics::TextRange,
  pub certain: bool,
  /// Whether it puts in (or may), rather than takes out: one of each may leave the size as it
  /// was, which raises nothing for a set, nor for a dict whose iterator does not come upon it.
  pub grows: bool,
}

/// Two scopes are the same state if what names resolve to is the same; the bookkeeping of what
/// is waiting to be forgotten is not part of that.
impl Scope {
  /// Whether the names a function defined in a module can reach hold what they held in
  /// `other`: the variables of every module, those of closures whose functions have returned,
  /// and what classes hold. The variables of the functions running now are not among them, nor
  /// what objects hold. Cheap: what is shared is compared by where it is, not by what it holds.
  pub fn globals_unchanged_since(&self, other: &Scope) -> bool {
    self.current_module == other.current_module
      && self.frames.first().zip(other.frames.first()).is_some_and(|(a, b)| a.same(b))
      && self.modules.groups.len() == other.modules.groups.len()
      && self.modules.groups.iter().zip(&other.modules.groups).all(|(a, b)| Rc::ptr_eq(a, b))
      && self.closed.same(&other.closed)
      && Rc::ptr_eq(&self.class_attrs, &other.class_attrs)
  }

  /// Gives each object of `renamed`, made since `since` (in a pass through a loop that began
  /// from it), the name of the one made in the same place in an earlier pass; see
  /// [`Heap::rename_made`]. Every reference this state holds to it is renamed: only frames and
  /// tables this state no longer shares with `since` can hold one.
  pub fn rename_made(&mut self, renamed: &[(ObjId, ObjId)], since: &Scope) {
    self.heap.rename_made(renamed, &since.heap);
    let map: crate::hash::HashMap<ObjId, ObjId> = renamed.iter().copied().collect();
    let rename = |id: ObjId| map.get(&id).copied().unwrap_or(id);
    let names_one = |ty: &Ty| {
      let mut found = Vec::new();
      ty.objects(&mut found);
      found.iter().any(|object| map.contains_key(&object.id))
    };
    let frame_names_one =
      |frame: &Shared| frame.vars.values().chain(frame.closed_params.values()).any(names_one);
    let rename_frame = |frame: &mut Shared| {
      if frame_names_one(frame) {
        let frame = &mut **frame;
        for ty in frame.vars.values_mut().chain(frame.closed_params.values_mut()) {
          ty.rename_objects(&rename);
        }
      }
    };
    for (index, frame) in self.frames.iter_mut().enumerate() {
      if !since.frames.get(index).is_some_and(|before| before.same(frame)) {
        rename_frame(frame);
      }
    }
    for (index, hidden) in self.hidden.iter_mut().enumerate() {
      let before = since.hidden.get(index);
      if before.is_some_and(|before| Rc::ptr_eq(before, hidden)) {
        continue;
      }
      for (at, frame) in Rc::make_mut(hidden).frames.iter_mut().enumerate() {
        if !before.and_then(|before| before.frames.get(at)).is_some_and(|before| before.same(frame)) {
          rename_frame(frame);
        }
      }
    }
    for (module, frame) in since.modules.differing(self.modules.clone()) {
      if frame_names_one(&frame)
        && let Some(frame) = self.modules.get_mut(module)
      {
        rename_frame(frame);
      }
    }
    let differing = self.closed.differing(&since.closed).into_iter();
    let naming: Vec<u32> = differing
      .filter(|(_, kept, _)| kept.is_some_and(|kept| frame_names_one(&kept.frame)))
      .map(|(activation, ..)| activation)
      .collect();
    for activation in naming {
      if let Some(kept) = self.closed.get_mut(activation) {
        rename_frame(&mut kept.frame);
      }
    }
    for ty in &mut self.lost {
      ty.rename_objects(&rename);
    }
    if !Rc::ptr_eq(&self.class_attrs, &since.class_attrs) && self.class_attrs.values().any(names_one) {
      for ty in Rc::make_mut(&mut self.class_attrs).values_mut() {
        ty.rename_objects(&rename);
      }
    }
    if !Rc::ptr_eq(&self.class_attr_before, &since.class_attr_before)
      && self.class_attr_before.values().flatten().any(names_one)
    {
      for ty in Rc::make_mut(&mut self.class_attr_before).values_mut().flatten() {
        ty.rename_objects(&rename);
      }
    }
  }
}

impl PartialEq for Scope {
  fn eq(&self, other: &Scope) -> bool {
    self.frames == other.frames
      && self.hidden == other.hidden
      && self.current_module == other.current_module
      && self.modules == other.modules
      && self.closed == other.closed
      && self.forgetting == other.forgetting
      && self.heap == other.heap
      && self.class_attrs == other.class_attrs
      && self.resized == other.resized
  }
}

/// What was written on classes on a path, by class and name; see [`Scope::class_attrs`].
pub type ClassAttrs = Rc<std::collections::BTreeMap<(usize, String), Ty>>;

impl Scope {
  /// What was written on classes on this path, to tell later whether it is still the same.
  pub fn class_attrs(&self) -> ClassAttrs {
    self.class_attrs.clone()
  }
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
      modules: ModuleFrames::default(),
      closed: SharedMap::default(),
      closed_within: SharedMap::default(),
      touched: Vec::new(),
      lost: Vec::new(),
      heap: Heap::default(),
      forgetting: false,
      handling_floor: 0,
      class_attrs: Rc::default(),
      class_attr_before: Rc::default(),
      resized: Rc::default(),
    }
  }
}

/// Every number in either of two lists that are each in order without repeats, in order
/// without repeats.
fn union_sorted(a: &[u32], b: &[u32]) -> Vec<u32> {
  let mut union = Vec::with_capacity(a.len().max(b.len()));
  let (mut i, mut j) = (0, 0);
  while i < a.len() && j < b.len() {
    match a[i].cmp(&b[j]) {
      std::cmp::Ordering::Less => {
        union.push(a[i]);
        i += 1;
      }
      std::cmp::Ordering::Greater => {
        union.push(b[j]);
        j += 1;
      }
      std::cmp::Ordering::Equal => {
        union.push(a[i]);
        i += 1;
        j += 1;
      }
    }
  }
  union.extend_from_slice(&a[i..]);
  union.extend_from_slice(&b[j..]);
  union
}

/// `name` in `frame` holds what it does, or any of `moments`: not those alone, since no path seen
/// may have led to one, and nothing is to be reported of it as if one had.
fn widen_var(frame: &mut Shared, name: &str, moments: Ty, heap: &mut Heap) {
  if frame.open_params.contains(name) {
    return;
  }
  // Not bound, at one of them.
  let moments = match moments.without_absent() {
    Some(bound) => {
      frame.deleted.insert(name.to_string());
      bound
    }
    None => moments,
  };
  let now = frame.vars.get(name);
  if now == Some(&moments) || moments == Ty::Never {
    return;
  }
  let mut joined = Ty::union(now.cloned().into_iter().chain([moments, Ty::External]));
  heap.compact(&mut joined);
  if now != Some(&joined) {
    set_var(&mut frame.vars, name, joined);
  }
}

impl Scope {
  pub fn push(&mut self, mut frame: Frame) {
    // The frames here are those the body's names are found in, innermost last.
    frame.parent = self.frames[1..]
      .iter()
      .rev()
      .find(|frame| frame.kind != FrameKind::Class)
      .map(|frame| frame.activation);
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
    let mut incoming = self.modules.take(module).unwrap_or_else(|| {
      Shared::new(Frame {
        kind: FrameKind::Module,
        activation: module as u32,
        ..Frame::default()
      })
    });
    // Code of another module running as part of inferring a definition must not rely on that
    // module's current values either.
    if self.forgetting {
      forget_module_values(&mut incoming, &Default::default());
    }
    let outgoing = std::mem::replace(&mut self.frames[0], incoming);
    self.modules.insert(previous, outgoing);
    self.current_module = module;
    previous
  }

  /// Drops the namespace of `module`, another than the one running: it has not been imported
  /// (its body raised), and runs again, in a namespace of its own, where it is next imported.
  pub fn drop_module(&mut self, module: usize) {
    if module != self.current_module {
      self.modules.take(module);
    }
  }

  fn module_frame(&self, module: usize) -> Option<&Frame> {
    let frame = if module == self.current_module {
      self.frames.first()
    } else {
      self.modules.get(module)
    };
    frame.map(|frame| &**frame)
  }

  /// Whether module `module`, as it is now (part way through running, perhaps), has bound
  /// `name`: on every path, on none, or `None` on some only, or for a module that has not run.
  pub fn module_binds(&self, module: usize, name: &str) -> Option<bool> {
    let frame = self.module_frame(module)?;
    match frame.vars.contains_key(name) {
      true if frame.unbound.contains_key(name) || frame.deleted.contains(name) => None,
      true => Some(true),
      false if frame.deleted.contains(name) => None,
      false => Some(false),
    }
  }

  /// Whether `module` has run, or is running.
  /// The module-level variables of `module`, as they are now, without copying them.
  pub fn module_vars(&self, module: usize) -> impl Iterator<Item = (&str, &Ty)> {
    self
      .module_frame(module)
      .into_iter()
      .flat_map(|frame| frame.vars.iter().map(|(name, value)| (&**name, value)))
  }

  pub fn has_run(&self, module: usize) -> bool {
    self.module_frame(module).is_some()
  }

  /// Whether a function definition is being inferred; see [`Scope::forget_values`].
  pub fn is_forgetting(&self) -> bool {
    self.forgetting
  }

  /// What the variables of the functions around this point hold.
  pub fn locals(&self) -> Vec<Ty> {
    self.frames[1..]
      .iter()
      .flat_map(|frame| frame.vars.values().cloned())
      .collect()
  }

  /// The type of module-level variable `name` of `module`, if the module has bound it.
  pub fn module_variable(&self, module: usize, name: &str) -> Option<&Ty> {
    self.module_frame(module)?.vars.get(name)
  }

  /// Every module-level variable of `module`, in definition order.
  pub fn module_variables(&self, module: usize) -> IndexMap<String, Ty> {
    self
      .module_frame(module)
      .map(|frame| {
        frame
          .vars
          .iter()
          .map(|(name, ty)| (name.to_string(), ty.clone()))
          .collect()
      })
      .unwrap_or_default()
  }

  /// What the module-level variables of `module` hold that holds objects or a module's
  /// namespace, if it has run. A function held there is given in `bare`, as one whose
  /// attributes are no longer known, and its `__dict__` in `found` if that holds objects.
  pub fn module_objects(&self, module: usize, found: &mut Vec<Ty>, bare: &mut Vec<usize>) {
    let Some(frame) = self.module_frame(module) else {
      return;
    };
    let mut namespaces = Vec::new();
    for value in frame.vars.values() {
      if let Ty::Function { id, dict, .. } = value {
        // What it holds that is an object is given up on; what is set on it is not known.
        if let Some(dict) = dict
          && self.heap.has_live(dict.id)
          && let contents = self.heap.contents(*dict)
          && contents.entries().is_none_or(|entries| !entries.is_empty())
          && contents.holds_objects()
        {
          found.push(Ty::Ref(*dict));
        }
        bare.push(*id);
        continue;
      }
      namespaces.clear();
      // A module's namespace (`g = globals()`) holds all the module does.
      value.namespaces(&mut namespaces);
      if value.holds_objects() || !namespaces.is_empty() {
        found.push(value.clone());
      }
    }
  }

  /// Binds module-level variable `name` of `module`.
  pub fn set_module_variable(&mut self, module: usize, name: &str, ty: Ty) {
    if ty == Ty::External && crate::heap::explaining() {
      crate::heap::note_module_variable_given_up(module, name);
    }
    if crate::heap::is_holding() {
      let place = Place::Module(module, name.to_string());
      crate::heap::note_bound(place, self.module_variable(module, name), &ty);
    }
    let frame = if module == self.current_module {
      self.frames.first_mut()
    } else {
      self.modules.get_mut(module)
    };
    if let Some(frame) = frame {
      frame.forget_held(name);
      set_var(&mut frame.vars, name, ty);
    }
  }

  /// How many frames names resolve in: one more inside a function or class body.
  pub fn frame_count(&self) -> usize {
    self.frames.len()
  }

  pub fn current_frame(&self) -> &Frame {
    self.frames.last().unwrap()
  }

  fn current_frame_mut(&mut self) -> &mut Frame {
    self.frames.last_mut().unwrap()
  }

  /// Records that this path went through a block that ended in a call that is not followed.
  pub fn note_unfollowed_end(&mut self) {
    self.current_frame_mut().through_unfollowed_end = true;
  }

  /// Joins the state of another path into this one, where a name the other path bound and
  /// this one did not (or the reverse) was not bound for `cause`. For `Cause::Loop`, this
  /// path is the way into the loop and the other the end of an iteration.
  pub fn merge_as(&mut self, other: Scope, cause: Cause) {
    debug_assert_eq!(self.frames.len(), other.frames.len());
    let mut lost = other.lost;
    // The objects first: joining variables may fold some of them together.
    lost.extend(self.heap.merge(&other.heap));
    let heap = &mut self.heap;
    for (frame, other) in self.frames.iter_mut().zip(other.frames) {
      lost.extend(Shared::merge(frame, other, heap, cause));
    }
    for (hidden, other) in self.hidden.iter_mut().zip(other.hidden) {
      if Rc::ptr_eq(hidden, &other) {
        continue;
      }
      let frames = &mut Rc::make_mut(hidden).frames;
      for (frame, other) in frames.iter_mut().zip(&other.frames) {
        lost.extend(Shared::merge(frame, other.clone(), heap, cause));
      }
    }
    // Shared between copies of the scope but for the closures one of them called or created.
    let differing = self.closed.differing(&other.closed).into_iter();
    let differing: Vec<(u32, Closed)> = differing
      .filter_map(|(activation, mine, other)| {
        let other = other?;
        let alike = mine.is_some_and(|mine| mine.frame.same(&other.frame) && mine.rebound == other.rebound);
        (!alike).then(|| (activation, other.clone()))
      })
      .collect();
    for (activation, other) in differing {
      match self.closed.get_mut(activation) {
        Some(kept) => {
          if kept.rebound != other.rebound {
            kept.rebound = either(&kept.rebound, &other.rebound);
          }
          lost.extend(Shared::merge(&mut kept.frame, other.frame, &mut self.heap, cause));
        }
        None => self.keep_closed(activation, other),
      }
    }
    let heap = &mut self.heap;
    // Changed in size on either path.
    if !Rc::ptr_eq(&self.resized, &other.resized) {
      let mine = Rc::make_mut(&mut self.resized);
      for (object, changes) in other.resized.iter() {
        let kept = mine.entry(*object).or_default();
        for change in changes {
          if !kept.contains(change) {
            kept.push(*change);
          }
        }
      }
    }
    // What was written on a class on both paths is either of what each wrote; on one path
    // only, it is what that path wrote or what the class had before, which is not kept here.
    if !Rc::ptr_eq(&self.class_attrs, &other.class_attrs) {
      let (mine, theirs) = (&self.class_attrs, &other.class_attrs);
      let written = mine.iter().filter(|(key, ty)| theirs.get(*key) != Some(*ty));
      let there_only = theirs.iter().filter(|(key, _)| !mine.contains_key(*key));
      let keys: Vec<(usize, String)> = written.chain(there_only).map(|(key, _)| key.clone()).collect();
      for key in keys {
        let mine = Rc::make_mut(&mut self.class_attrs);
        let joined = match (mine.get(&key), other.class_attrs.get(&key)) {
          (Some(a), Some(b)) => {
            let mut joined = a.join(b);
            heap.compact(&mut joined);
            if heap.loses(&[a, b], &joined) {
              lost.push(a.clone());
              lost.push(b.clone());
            }
            joined
          }
          // Written on one path only: what it wrote, or what the class had before, which the
          // other path still has (`Absent` for nothing); not known if that was not recorded.
          (Some(written), None) | (None, Some(written)) => {
            let before = self
              .class_attr_before
              .get(&key)
              .or_else(|| other.class_attr_before.get(&key))
              .cloned();
            match before {
              Some(before) => {
                let written = match written {
                  // Taken out on that path: not there.
                  Ty::Never => Ty::Absent,
                  written => written.clone(),
                };
                let mut joined = Ty::union([written, before.unwrap_or(Ty::Absent)]);
                heap.compact(&mut joined);
                joined
              }
              None => Ty::External,
            }
          }
          (None, None) => continue,
        };
        mine.insert(key, joined);
      }
    }
    // What each path recorded of what was there before, for joins still to come.
    if !Rc::ptr_eq(&self.class_attr_before, &other.class_attr_before) {
      for (key, before) in other.class_attr_before.iter() {
        if !self.class_attr_before.contains_key(key) {
          Rc::make_mut(&mut self.class_attr_before).insert(key.clone(), before.clone());
        }
      }
    }
    // Both paths carry what was already there when they forked, and usually nothing else.
    if self.touched != other.touched {
      self.touched = union_sorted(&self.touched, &other.touched);
    }
    for ty in lost {
      if !self.lost.contains(&ty) {
        self.lost.push(ty);
      }
    }
    // A module that has run on one path only holds, on the other, what it held before it
    // ran, which is nothing: had it run there it would hold anything. What it holds after the
    // join is not known.
    for module in self.modules.missing_from(&other.modules) {
      if let Some(frame) = self.modules.get_mut(module) {
        frame.vars.values_mut().for_each(forget_data);
      }
    }
    for (module, other) in self.modules.differing(other.modules) {
      match self.modules.get_mut(module) {
        Some(frame) => {
          for ty in Shared::merge(frame, other, &mut self.heap, cause) {
            if !self.lost.contains(&ty) {
              self.lost.push(ty);
            }
          }
        }
        // Run on the other path only.
        None => {
          let mut other = other;
          other.vars.values_mut().for_each(forget_data);
          self.modules.insert(module, other);
        }
      }
    }
  }

  /// Whether a variable of any frame (of functions running, of modules, and those closures
  /// keep) or an attribute written on a class refers to object `id` directly.
  pub fn refers_to(&self, id: crate::ty::ObjId) -> bool {
    self.refers_to_from(id, 0)
  }

  /// [`Scope::refers_to`], leaving out the frame of the function running (or the module, at its
  /// top level).
  pub fn refers_to_elsewhere(&self, id: crate::ty::ObjId) -> bool {
    self.refers_to_from(id, 1)
  }

  /// Gives every reference to object `id` that a variable of the frame of the function running
  /// holds kind `kind` (see [`Ty::rekind_object`]).
  pub fn rekind_running(&mut self, id: crate::ty::ObjId, kind: crate::ty::ObjectKind) {
    if let Some(frame) = self.frames.last_mut() {
      let frame = &mut **frame;
      for ty in frame.vars.values_mut().chain(frame.closed_params.values_mut()) {
        ty.rekind_object(id, kind);
      }
    }
  }

  /// [`Scope::refers_to`], leaving out the last `skip` frames of those running.
  fn refers_to_from(&self, id: crate::ty::ObjId, skip: usize) -> bool {
    let mut found = Vec::new();
    let mut holds = |value: &Ty| {
      found.clear();
      value.objects(&mut found);
      found.iter().any(|object| object.id == id)
    };
    let running = &self.frames[..self.frames.len().saturating_sub(skip)];
    let frames = running
      .iter()
      .chain(self.hidden.iter().flat_map(|hidden| &hidden.frames))
      .chain(self.modules.groups.iter().flat_map(|group| group.iter().flatten()))
      .chain(self.closed.values().map(|closed| &closed.frame));
    for frame in frames {
      if frame.vars.values().chain(frame.closed_params.values()).any(&mut holds) {
        return true;
      }
    }
    self.class_attrs.values().any(holds)
  }

  /// What attribute `attr` of class `class` was last given on this path, if it was written
  /// since the class was made.
  pub fn class_attr(&self, class: usize, attr: &str) -> Option<&Ty> {
    self.class_attrs.get(&(class, attr.to_string()))
  }

  /// The names class `class` has been given on this path.
  pub fn class_attr_names(&self, class: usize) -> Vec<String> {
    self
      .class_attrs
      .range((class, String::new())..)
      .take_while(|((owner, _), _)| *owner == class)
      .map(|((_, name), _)| name.clone())
      .collect()
  }

  /// Records, before this path first writes `attr` on class `class`, what the class itself
  /// holds under it now (`None` for nothing, where what it inherits is read): what another
  /// path that does not write it has.
  pub fn note_class_attr_before(&mut self, class: usize, attr: &str, before: Option<Ty>) {
    let key = (class, attr.to_string());
    if self.class_attrs.contains_key(&key) || self.class_attr_before.contains_key(&key) {
      return;
    }
    Rc::make_mut(&mut self.class_attr_before).insert(key, before);
  }

  /// Class `class` is given `value` under `attr` on this path.
  pub fn set_class_attr(&mut self, class: usize, attr: &str, value: Ty) {
    if crate::heap::is_holding() {
      // Taken out of its namespace: not there.
      let held = |ty: &Ty| if *ty == Ty::Never { Ty::Absent } else { ty.clone() };
      let before = match self.class_attr(class, attr) {
        Some(before) => Some(held(before)),
        None => self
          .class_attr_before
          .get(&(class, attr.to_string()))
          .map(|before| before.clone().unwrap_or(Ty::Absent)),
      };
      crate::heap::note_bound(Place::Class(class, attr.to_string()), before.as_ref(), &held(&value));
    }
    Rc::make_mut(&mut self.class_attrs).insert((class, attr.to_string()), value);
  }

  /// What was written on class `class` under `attr` on this path is no longer known: it is
  /// what the class says on every path.
  pub fn forget_class_attr(&mut self, class: usize, attr: &str) {
    if self.class_attr(class, attr).is_some() {
      Rc::make_mut(&mut self.class_attrs).remove(&(class, attr.to_string()));
    }
    if self.class_attr_before.contains_key(&(class, attr.to_string())) {
      Rc::make_mut(&mut self.class_attr_before).remove(&(class, attr.to_string()));
    }
  }

  /// Every attribute written on a class on this path, which this path no longer keeps.
  pub fn take_class_attrs(&mut self) -> Vec<((usize, String), Ty)> {
    self.class_attr_before = Rc::default();
    Rc::unwrap_or_clone(std::mem::take(&mut self.class_attrs))
      .into_iter()
      .collect()
  }

  /// The values a join stopped naming since the last call; see [`Frame::merge`].
  pub fn take_lost(&mut self) -> Vec<Ty> {
    std::mem::take(&mut self.lost)
  }

  /// The closure environments created or possibly changed since the last call.
  pub fn take_touched(&mut self) -> Vec<u32> {
    std::mem::take(&mut self.touched)
  }

  /// Records that the closure environment of `activation` was created or may have changed.
  fn touch(&mut self, activation: u32) {
    if let Err(at) = self.touched.binary_search(&activation) {
      self.touched.insert(at, activation);
    }
  }

  /// Forgets what every variable everywhere holds, other than code. For when the checker has
  /// lost track of what a piece of the program did and cannot say what it left untouched.
  pub fn forget_all_data(&mut self) {
    let hidden = self.hidden.iter_mut().flat_map(|hidden| &mut Rc::make_mut(hidden).frames);
    for frame in self.frames.iter_mut().chain(hidden) {
      forget_frame_data(frame);
    }
    self.modules.for_each_mut(
      |frame| !keeps_data(frame),
      |frame| frame.vars.values_mut().for_each(forget_data),
    );
    let changed: Vec<u32> = self
      .closed
      .iter()
      .filter(|(_, kept)| !keeps_data(&kept.frame))
      .map(|(activation, _)| activation)
      .collect();
    for activation in changed {
      if let Some(kept) = self.closed.get_mut(activation) {
        forget_frame_data(&mut kept.frame);
      }
      self.touch(activation);
    }
    self.heap.forget_all();
  }

  /// Whether a variable, anywhere, holds a function `wanted` says yes to: in a frame, a
  /// caller's frame, a module or a kept closure environment. Only what the variables hold
  /// themselves, not the objects they refer to. The search stops at the first.
  pub fn holds_function(&self, wanted: &dyn Fn(crate::ty::FuncId) -> bool) -> bool {
    let hidden = self.hidden.iter().flat_map(|hidden| &hidden.frames);
    let closed = self.closed.values().map(|kept| &kept.frame);
    self
      .frames
      .iter()
      .chain(hidden)
      .chain(self.modules.values())
      .chain(closed)
      .any(|frame| frame.vars.values().any(|ty| ty.any_function(wanted)))
  }

  /// Whether a kept closure environment is that of a run inside the run with this activation.
  pub fn has_closed_within(&self, activation: u32) -> bool {
    self.closed_within.get(activation).is_some_and(|count| *count > 0)
  }

  /// Keeps `kept` as the closure environment of `activation`, in place of any there was.
  fn keep_closed(&mut self, activation: u32, kept: Closed) {
    let before = self.closed.get(activation).and_then(|before| before.parent);
    if before != kept.parent {
      if let Some(count) = before.and_then(|parent| self.closed_within.get_mut(parent)) {
        *count -= 1;
      }
      if let Some(parent) = kept.parent {
        let count = self.closed_within.get(parent).copied().unwrap_or(0);
        self.closed_within.insert(parent, count + 1);
      }
    }
    self.closed.insert(activation, kept);
  }

  /// The runs whose closure environments are kept now.
  pub fn closed_activations(&self) -> HashSet<u32> {
    self.closed.iter().map(|(activation, _)| activation).collect()
  }

  /// Records in `made`, as they are now, the closure environments kept since `before`, when a
  /// module's body has run: those of the module whose body made them, which is the first to
  /// end (a module that imported it, ending later, may have changed them since).
  pub fn keep_made(&self, before: &HashSet<u32>, made: &mut MadeClosures) {
    for (activation, kept) in self.closed.iter() {
      if !before.contains(&activation) {
        made.0.entry(activation).or_insert_with(|| kept.clone());
      }
    }
  }

  /// Between two programs (9.1): puts the environment back as the body of the module that
  /// made it left it (see [`Scope::keep_made`]), which is how a file that imports the module
  /// finds it; one no module's body made is forgotten. Whether it was otherwise.
  pub fn put_back_closed(&mut self, activation: u32, made: &MadeClosures) -> bool {
    let Some(now) = self.closed.get(activation) else {
      return false;
    };
    match made.0.get(&activation) {
      Some(then) if now.frame.same(&then.frame) || now.frame == then.frame => false,
      Some(then) => {
        let then = then.clone();
        let changed = now.changed_since(&then);
        self.keep_closed(activation, then);
        changed
      }
      None => {
        self.forget_kept(activation);
        false
      }
    }
  }

  /// Every closure environment kept now, to compare against later.
  pub fn snapshot_closed(&self) -> ClosedSnapshot {
    ClosedSnapshot(self.closed.clone())
  }

  /// The closure environments that were kept at `before`, a state this one came from, and are
  /// not as they were then: each with what it was then and what it is now.
  pub fn closed_writes_since(&self, before: &ClosedSnapshot) -> Vec<(u32, ClosedEnv, ClosedEnv)> {
    self
      .closed
      .differing(&before.0)
      .into_iter()
      .filter_map(|(activation, now, then)| {
        let (now, then) = (now?, then?);
        now.changed_since(then)
          .then(|| (activation, ClosedEnv(then.clone()), ClosedEnv(now.clone())))
      })
      .collect()
  }

  /// The closure environment of `activation` as it is now, if it is kept.
  pub fn closed_env(&self, activation: u32) -> Option<ClosedEnv> {
    self.closed.get(activation).cloned().map(ClosedEnv)
  }

  /// Makes the closure environment of `activation` what `env` holds.
  pub fn set_closed_env(&mut self, activation: u32, env: &ClosedEnv) {
    self.keep_closed(activation, env.0.clone());
    self.touch(activation);
  }

  /// Any function defined in the run `activation` may have run, unseen: forgets what the
  /// variables those declare `nonlocal` hold, and what every object the run's variables reach
  /// holds. Which object any other variable holds is as it was (see [`Closed::rebound`]).
  pub fn forget_closed(&mut self, activation: u32) {
    if self.closed.contains_key(activation) {
      self.forget_kept(activation);
      self.touch(activation);
    }
  }

  /// [`Scope::forget_closed`], not to be put back for the next program.
  fn forget_kept(&mut self, activation: u32) {
    let Some(kept) = self.closed.get_mut(activation) else {
      return;
    };
    for ty in kept.frame.vars.values() {
      for object in self.heap.reachable(ty) {
        self.heap.forget(object);
      }
    }
    let rebound = kept.rebound.clone();
    for (name, ty) in kept.frame.vars.iter_mut() {
      if rebound.iter().any(|rebound| **rebound == **name) {
        forget_data(ty);
      }
    }
  }

  /// [`Scope::forget_closed`] for what one function defined in the run `activation` may have
  /// done there, run unseen: rebound the variables it (or a function inside it) declares
  /// `nonlocal`, and changed the objects it reaches through the variables it reads. A variable
  /// it only reads still holds what it did: peewee's operator methods are closures, each
  /// reading the `inv` its factory was given.
  pub fn forget_closed_by(&mut self, activation: u32, reads: &[String], rebinds: &[String]) {
    if !self.closed.contains_key(activation) {
      return;
    }
    if let Some(kept) = self.closed.get_mut(activation) {
      let touched = |name: &str| reads.iter().any(|read| read == name) || rebinds.iter().any(|rebound| rebound == name);
      for (name, ty) in kept.frame.vars.iter() {
        if touched(name) {
          for object in self.heap.reachable(ty) {
            self.heap.forget(object);
          }
        }
      }
      for (name, ty) in kept.frame.vars.iter_mut() {
        if rebinds.iter().any(|rebound| **rebound == **name) {
          forget_data(ty);
        }
      }
    }
    if !rebinds.is_empty() {
      self.touch(activation);
    }
  }

  /// Whether what is written on classes on this path differs from what it was in `before`, an
  /// earlier state of the same path.
  pub fn class_attrs_changed(&self, before: &Scope) -> bool {
    !Rc::ptr_eq(&self.class_attrs, &before.class_attrs) && self.class_attrs != before.class_attrs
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
        if before.vars.get(name) != Some(ty) && !changed.iter().any(|seen: &String| **seen == **name) {
          changed.push(name.to_string());
        }
      }
    }
    changed
  }

  /// `name` in the frame at `index`, as [`crate::heap::note_bound`] is told of it.
  fn place_in(&self, index: usize, name: &str) -> Place {
    match index {
      0 => Place::Module(self.current_module, name.to_string()),
      index => Place::Run(self.frames[index].activation, name.to_string()),
    }
  }

  /// For a point reached from anywhere since `before`, an earlier state this one came from,
  /// where something raised (8.4): each object, attribute of a class and variable outside the
  /// bodies that ran holds what it held at some moment, as `held` says. Any other variable that
  /// is not as it was is forgotten, since it may hold something neither state shows. What a
  /// parameter must provide goes back to what it was. `class_says` gives what a class holds
  /// under an attribute on a path that says nothing of it.
  pub fn widen_to_held(&mut self, before: &Scope, held: &HeldStores, class_says: impl Fn(usize, &str) -> Option<Ty>) {
    let mut forgotten = Vec::new();
    for (index, (frame, before)) in self.frames.iter().zip(&before.frames).enumerate() {
      if frame.same(before) {
        continue;
      }
      for (name, ty) in frame.vars.iter().filter(|(name, ty)| before.vars.get(*name) != Some(*ty)) {
        let value = match before.vars.get(name) {
          Some(earlier) if frame.open_params.contains(&**name) => earlier.clone(),
          _ => {
            let kept = held.places.get(&self.place_in(index, name));
            if kept.is_some_and(|kept| Ty::union([kept.clone(), ty.clone()]) == *kept) {
              continue;
            }
            Ty::External
          }
        };
        forgotten.push((index, name.clone(), value));
      }
    }
    for (index, name, value) in forgotten {
      self.frames[index].forget_held(&name);
      self.frames[index].vars.insert(name, value);
    }
    let roots: Vec<Ty> = held.places.values().cloned().collect();
    self.heap.widen_to_held(held, &roots);
    for (place, moments) in &held.places {
      let mut moments = moments.clone();
      match place {
        Place::Class(class, attr) => {
          let key = (*class, attr.clone());
          let shown = |ty: &Ty| if *ty == Ty::Never { Ty::Absent } else { ty.clone() };
          // What the paths that did not raise, and the one into the statement, hold there: one
          // that did not write it has what the class had before (`Absent` for nothing).
          let unwritten = match self.class_attr_before.get(&key) {
            Some(before) => Some(before.clone().unwrap_or(Ty::Absent)),
            None => class_says(*class, attr),
          };
          let seen = [&self.class_attrs, &before.class_attrs]
            .into_iter()
            .filter_map(|attrs| attrs.get(&key).map(shown).or_else(|| unwritten.clone()))
            .reduce(|a, b| Ty::union([a, b]));
          let found = match &seen {
            Some(seen) => Ty::union([seen.clone(), moments]),
            None => moments,
          };
          if Some(&found) == seen.as_ref() {
            continue;
          }
          let only_unset = seen.is_some_and(|seen| found == Ty::union([seen, Ty::Absent]));
          // The module that made the class has run to its end, and what it gave the class is
          // the class's on every path (see `TyCheck::commit_class_writes`): that it was not
          // there before is over.
          let settled = [&self.class_attrs, &before.class_attrs]
            .iter()
            .all(|attrs| !attrs.contains_key(&key))
            && !self.class_attr_before.contains_key(&key);
          if only_unset && settled {
            continue;
          }
          // Only that it was not there yet, or something no path seen may have led to: nothing
          // is to be reported of that as if one had.
          moments = match only_unset {
            true => found,
            false => Ty::union([found, Ty::External]),
          };
          self.heap.compact(&mut moments);
          // A path that did not write it has what it held before, which is among these.
          if !self.class_attr_before.contains_key(&key) {
            Rc::make_mut(&mut self.class_attr_before).insert(key.clone(), Some(moments.clone()));
          }
          if self.class_attrs.get(&key) != Some(&moments) {
            Rc::make_mut(&mut self.class_attrs).insert(key, moments);
          }
        }
        Place::Module(module, name) => {
          let heap = &mut self.heap;
          let frame = if *module == self.current_module {
            self.frames.first_mut()
          } else {
            self.modules.get_mut(*module)
          };
          if let Some(frame) = frame {
            widen_var(frame, name, moments, heap);
          }
        }
        Place::Run(activation, name) => {
          let heap = &mut self.heap;
          if let Some(frame) = running_frame_mut(&mut self.frames, &mut self.hidden, *activation) {
            widen_var(frame, name, moments, heap);
          } else if let Some(kept) = self.closed.get_mut(*activation) {
            widen_var(&mut kept.frame, name, moments, heap);
            self.touch(*activation);
          }
        }
      }
    }
  }

  /// Forgets what the module-level variables of `module` hold, other than code.
  pub fn forget_module_data(&mut self, module: usize) {
    let frame = if module == self.current_module {
      self.frames.first_mut()
    } else {
      self.modules.get_mut(module)
    };
    if let Some(frame) = frame {
      frame.vars.values_mut().for_each(forget_data);
    }
  }

  /// Forgets everything about the variables of the current module: used when the checker gives
  /// up part way through a module-level statement and no longer knows what it did.
  pub fn forget_module(&mut self) {
    if crate::heap::explaining() {
      for name in self.frames[0].vars.keys() {
        crate::heap::note_module_variable_given_up(self.current_module, name);
      }
    }
    for ty in self.frames[0].vars.values_mut() {
      *ty = Ty::External;
    }
    self.heap.forget_all();
  }

  /// Forgets the values of the variables a function body can see, keeping their types. Used
  /// when inferring a function definition: the body runs later, when the variables around it
  /// may hold something else. Other modules' variables are forgotten as they come into view.
  /// `kept_whole` are objects nothing in the program can change: they keep what they hold.
  /// `steady` are names of the module's that nothing binds again: one bound to a value that
  /// cannot change keeps it.
  pub fn forget_values(&mut self, rebound: &[String], kept_whole: &[crate::ty::ObjId], steady: &std::sync::Arc<[String]>) {
    self.forgetting = true;
    self.heap.forget_values(kept_whole);
    for (index, frame) in self.frames.iter_mut().enumerate() {
      match (index, frame.kind) {
        (0, FrameKind::Module) => forget_module_values(frame, steady),
        _ => forget_frame_values(frame, &[]),
      }
    }
    // A name that is bound more than once, in the module or in a function around this one,
    // may be bound to something else of another type altogether (another function, say) by
    // the time the body runs.
    for name in rebound {
      for frame in &mut self.frames {
        if frame.vars.get(name.as_str()).is_some_and(|ty| *ty != Ty::External)
          && let Some(ty) = frame.vars.get_mut(name.as_str())
        {
          *ty = Ty::External;
        }
      }
    }
  }

  /// Index of the frame in which `name` resolves, as seen from the innermost frame.
  fn resolve(&self, name: &str) -> Option<usize> {
    let last = self.frames.len() - 1;
    if self.frames[last].declared.get(name) == Some(&Declared::Global) {
      return self.frames[0].vars.contains_key(name).then_some(0);
    }
    // A name a class body binds is looked up there and then in the module: not in the
    // functions around it.
    let own = &self.frames[last];
    if own.kind == FrameKind::Class && own.class_locals.contains(name) {
      return [last, 0]
        .into_iter()
        .find(|index| self.frames[*index].vars.contains_key(name));
    }
    (0..=last).rev().find(|index| {
      let frame = &self.frames[*index];
      // A class body's names are visible only in the class body itself.
      (*index == last || frame.kind != FrameKind::Class) && frame.vars.contains_key(name)
    })
  }

  /// Whether a function whose names are seen here binds `name`: not the module, nor a class body.
  pub fn is_bound_in_a_function(&self, name: &str) -> bool {
    let mut frames = self.frames.iter().skip(1);
    frames.any(|frame| frame.kind == FrameKind::Function && frame.vars.contains_key(name))
  }

  /// The frame of the call `activation`, while that call runs (it may be below the current
  /// one), or as the call left it if it has returned and a closure kept it; and the run of the
  /// function around it.
  fn activation_frame(&self, activation: u32) -> Option<(&Frame, Option<u32>)> {
    // The frames visible now, then those of the callers a call being evaluated has hidden,
    // innermost first.
    let hidden = self
      .hidden
      .iter()
      .rev()
      .flat_map(|hidden| hidden.frames.iter().rev());
    if let Some(frame) = self
      .frames
      .iter()
      .rev()
      .chain(hidden)
      .find(|frame| frame.is_run(activation))
    {
      return Some((frame, frame.parent));
    }
    let kept = self.closed.get(activation)?;
    Some((&kept.frame, kept.parent))
  }

  /// The run of `activation` or of a function around it whose frame binds `name`, innermost
  /// first: where a function defined in `activation` finds the name.
  fn binding_activation(&self, activation: u32, name: &str) -> Option<u32> {
    let mut at = Some(activation);
    while let Some(activation) = at {
      let (frame, parent) = self.activation_frame(activation)?;
      if frame.vars.contains_key(frame.aliased(name)) {
        return Some(activation);
      }
      at = parent;
    }
    None
  }

  /// What `name` holds for a function defined in the call `activation`: in that call's frame,
  /// or in the frame of a function around it, as each is now (see
  /// [`Scope::activation_frame`]). `None` if none of them binds it.
  pub fn lookup_in_activation(&self, activation: u32, name: &str) -> Option<&Ty> {
    let activation = self.binding_activation(activation, name)?;
    let (frame, _) = self.activation_frame(activation)?;
    frame.vars.get(frame.aliased(name))
  }

  /// Gives `name` the value `ty` where [`Scope::lookup_in_activation`] finds it. Whether one of
  /// those frames binds the name.
  pub fn narrow_in_activation(&mut self, activation: u32, name: &str, ty: Ty) -> bool {
    let Some(activation) = self.binding_activation(activation, name) else {
      return false;
    };
    if crate::heap::is_holding() {
      crate::heap::note_bound(Place::Run(activation, name.to_string()), None, &ty);
    }
    if let Some(frame) = running_frame_mut(&mut self.frames, &mut self.hidden, activation) {
      let name = frame.aliased(name).to_string();
      return match frame.vars.get_mut(name.as_str()) {
        Some(slot) => {
          *slot = ty;
          true
        }
        None => false,
      };
    }
    let Some(kept) = self.closed.get_mut(activation) else {
      return false;
    };
    let Some(slot) = kept.frame.vars.get_mut(name) else {
      return false;
    };
    *slot = ty;
    self.touch(activation);
    true
  }

  /// Whether `name` is found in a frame other than the module's: a local, or one of a function
  /// around this one.
  pub fn is_local(&self, name: &str) -> bool {
    self.resolve(name).is_some_and(|index| index > 0)
  }

  pub fn lookup(&self, name: &str) -> Option<&Ty> {
    let index = self.resolve(name)?;
    let frame = &self.frames[index];
    frame.vars.get(frame.aliased(name))
  }

  /// What `name` holds, where it is bound in the innermost frame on every path to here.
  pub fn certainly_bound(&self, name: &str) -> Option<&Ty> {
    let frame = self.current_frame();
    if frame.unbound.contains_key(name) || frame.deleted.contains(name) {
      return None;
    }
    frame.vars.get(frame.aliased(name))
  }

  pub fn lookup_mut(&mut self, name: &str) -> Option<&mut Ty> {
    let index = self.resolve(name)?;
    let frame: &mut Frame = &mut self.frames[index];
    match frame.aliases.get(name) {
      Some(param) => frame.vars.get_mut(param.as_str()),
      None => frame.vars.get_mut(name),
    }
  }

  /// The parameter `name` stands for in the innermost frame, if it is another name for one.
  pub fn alias_of(&self, name: &str) -> Option<String> {
    self.current_frame().aliases.get(name).cloned()
  }

  /// Makes `name`, just bound in the innermost frame to the value of `param`, another name for
  /// that parameter, when `param` is (or stands for) one still collecting constraints and
  /// `name` is an ordinary variable of this body. Returns whether it did.
  pub fn alias(&mut self, name: &str, param: &str) -> bool {
    let last = self.frames.len() - 1;
    let param = self.frames[last].aliased(param).to_string();
    let frame = &self.frames[last];
    if name == param
      || self.binding_frame(name) != last
      || !frame.open_params.contains(&param)
      || frame.is_param(name)
      || frame.elements.contains_key(name)
      || frame.volatile.contains_key(name)
      || frame.kind != FrameKind::Function
    {
      return false;
    }
    let frame = &mut self.frames[last];
    frame.guarded.retain(|(guarded, _)| guarded != name);
    frame.lacking.retain(|(lacking, _)| lacking != name);
    frame.named_from.shift_remove(name);
    frame.contrary.shift_remove(name);
    frame.gone_through.remove(name);
    frame.forget_held(name);
    frame.aliases.insert(name.to_string(), param);
    true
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
      // The function around it that has the variable; or, when none has bound it yet on
      // this path, the nearest function around it.
      Some(Declared::Nonlocal) => {
        let enclosing = || {
          (1..last)
            .rev()
            .filter(|index| self.frames[*index].kind == FrameKind::Function)
        };
        enclosing()
          .find(|index| self.frames[*index].vars.contains_key(name))
          .or_else(|| enclosing().next())
          .unwrap_or(last)
      }
      None => last,
    }
  }

  /// Marks `name`, as seen from the innermost frame, as reachable at any time by code we do not
  /// evaluate (`rebound`: which may also assign it). A name not bound yet is taken to be a
  /// module variable.
  /// [`Scope::mark_volatile`] for module-level variable `name` of `module`.
  pub fn mark_module_volatile(&mut self, module: usize, name: &str, rebound: bool) {
    let frame = if module == self.current_module {
      self.frames.first_mut()
    } else {
      self.modules.get_mut(module)
    };
    if let Some(frame) = frame {
      if rebound {
        frame.unalias(name);
      }
      *frame.volatile.entry(name.to_string()).or_insert(false) |= rebound;
    }
  }

  pub fn mark_volatile(&mut self, name: &str, rebound: bool) {
    let index = self.resolve(name).unwrap_or(0);
    if rebound {
      self.frames[index].unalias(name);
    }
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

  /// Unbinds `name` where an assignment in the innermost frame would bind it (`del name`).
  pub fn unbind(&mut self, name: &str) {
    let target = self.binding_frame(name);
    // A handler may start where it is not bound.
    crate::heap::note_bound(self.place_in(target, name), self.frames[target].vars.get(name), &Ty::Absent);
    let frame = &mut self.frames[target];
    frame.aliases.shift_remove(name);
    frame.unalias_all(name);
    if frame.open_params.remove(name) {
      let constraint = frame.vars.get(name).cloned().unwrap_or(Ty::External);
      frame.closed_params.insert(name.to_string(), constraint);
    }
    frame.guarded.retain(|(guarded, _)| guarded != name);
    frame.lacking.retain(|(lacking, _)| lacking != name);
    frame.named_from.shift_remove(name);
    frame.contrary.shift_remove(name);
    frame.gone_through.remove(name);
    frame.forget_held(name);
    frame.unbound.shift_remove(name);
    frame.vars.shift_remove(name);
    frame.deleted.insert(name.to_string());
  }

  /// Binds `name` where an assignment in the innermost frame binds it.
  /// Binds `name` in the module being run, as its own statement will (see
  /// [`TyCheck::bind_tables_bound_later`]).
  pub fn bind_in_module(&mut self, name: &str, ty: Ty) {
    if let Some(frame) = self.frames.first_mut() {
      frame.vars.insert(name.into(), ty);
    }
  }

  pub fn define(&mut self, name: &str, ty: Ty) {
    let target = self.binding_frame(name);
    // Bound where code outside this body sees it.
    if (target == 0 || target + 1 < self.frames.len()) && crate::heap::is_holding() {
      let place = self.place_in(target, name);
      crate::heap::note_bound(place, self.frames[target].vars.get(name), &ty);
    }
    let frame = &mut self.frames[target];
    frame.aliases.shift_remove(name);
    frame.unalias_all(name);
    if frame.open_params.remove(name) {
      let constraint = frame.vars.get(name).cloned().unwrap_or(Ty::External);
      frame.closed_params.insert(name.to_string(), constraint);
    }
    frame.guarded.retain(|(guarded, _)| guarded != name);
    frame.lacking.retain(|(lacking, _)| lacking != name);
    frame.named_from.shift_remove(name);
    frame.contrary.shift_remove(name);
    frame.gone_through.remove(name);
    frame.forget_held(name);
    frame.unbound.shift_remove(name);
    set_var(&mut frame.vars, name, ty);
  }

  /// The conditions of joins deeper than `depth` are no longer in force: a read here is
  /// under no more of them than of those around this point.
  pub fn leave_conditions(&mut self, depth: u32) {
    let deeper = |paths: &Unbound| {
      paths
        .paths
        .iter()
        .any(|path| path.ordinary.is_some_and(|join| join > depth))
    };
    if !self.current_frame().unbound.values().any(deeper) {
      return;
    }
    for paths in self.current_frame_mut().unbound.values_mut() {
      if deeper(paths) {
        for path in &mut paths.paths {
          if let Some(join) = &mut path.ordinary {
            *join = (*join).min(depth);
          }
        }
        paths.normalize();
      }
    }
  }

  /// Records that `name` is bound in the innermost frame on every path to this point.
  pub fn mark_bound(&mut self, name: &str) {
    if self.current_frame().unbound.contains_key(name) {
      self.current_frame_mut().unbound.shift_remove(name);
    }
  }

  /// Records that `name`, bound in the innermost frame, is not bound on the paths that took
  /// some turn for `cause`, and on no others.
  pub fn mark_unbound(&mut self, name: &str, cause: Cause) {
    let frame = self.current_frame_mut();
    if frame.vars.contains_key(name) {
      frame.unbound.insert(name.into(), Unbound::of(cause));
    }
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
        unbound: frame.unbound.shift_remove(*name),
      })
      .collect();
    HiddenLocals(hidden)
  }

  /// Drops whatever the names hold now and puts back what [`Scope::hide_locals`] took out.
  pub fn restore_locals(&mut self, hidden: HiddenLocals) {
    let frame = self.current_frame_mut();
    for local in hidden.0 {
      frame.vars.shift_remove(local.name.as_str());
      frame.open_params.remove(&local.name);
      frame.closed_params.shift_remove(&local.name);
      frame.unbound.shift_remove(local.name.as_str());
      frame.guarded.retain(|(guarded, _)| *guarded != local.name);
      frame.lacking.retain(|(lacking, _)| *lacking != local.name);
      frame.named_from.shift_remove(local.name.as_str());
      frame.contrary.shift_remove(local.name.as_str());
      frame.gone_through.remove(local.name.as_str());
      frame.forget_held(local.name.as_str());
      if let Some(unbound) = local.unbound {
        frame.unbound.insert(local.name.as_str().into(), unbound);
      }
      if let Some(value) = local.value {
        set_var(&mut frame.vars, &local.name, value);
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

  /// Whether `name` is a parameter of the function being defined that is still collecting
  /// constraints.
  pub fn is_open_param(&self, name: &str) -> bool {
    let frame = self.current_frame();
    frame.open_params.contains(frame.aliased(name))
  }

  /// Records that this path has checked `name` for `attr` (`None`: for its whole type), so
  /// reading it places no requirement on callers.
  /// On this path, variable `name` holds a name one of `classes` (classes of the standard
  /// library, as [`Ty::Stub`]s) defines (see `Frame::named_from`).
  pub fn note_named_from(&mut self, name: &str, classes: Vec<Ty>) {
    self.current_frame_mut().named_from.insert(name.to_string(), classes);
  }

  /// Records that a test narrowed `name` on this path to what its annotation says it is not, from
  /// `before` (see `Frame::contrary`).
  pub fn note_contrary(&mut self, name: &str, before: Ty) {
    let frame = self.current_frame_mut();
    if !frame.contrary.contains_key(name) {
      frame.contrary.insert(name.to_string(), before);
    }
  }

  /// What `name` held before a test narrowed it on this path against its annotation, if one did
  /// (see `Frame::contrary`).
  pub fn contrary(&self, name: &str) -> Option<&Ty> {
    self.current_frame().contrary.get(name)
  }

  /// Records that the body goes through parameter `name` here, `to_the_end` or perhaps not: the
  /// parameter it stands for, and whether some path to this point has already gone through it
  /// to the end. `None` where `name` is not a parameter whose requirements are being collected.
  pub fn note_gone_through(&mut self, name: &str, to_the_end: bool) -> Option<(String, bool)> {
    let alias = self.alias_of(name);
    let name = alias.as_deref().unwrap_or(name);
    if !self.is_open_param(name) {
      return None;
    }
    let frame = self.current_frame_mut();
    let again = frame.gone_through.contains(name);
    if to_the_end {
      frame.gone_through.insert(name.to_string());
    }
    Some((name.to_string(), again))
  }

  /// `name`, bound in the current frame, holds what `test` (of `module`, reading `reads`) gave.
  pub fn note_held_test(&mut self, name: &str, module: usize, test: hir::ExprId, reads: Vec<String>) {
    let last = self.frames.len() - 1;
    if self.resolve(name) != Some(last) {
      return;
    }
    self.frames[last].held_tests.insert(name.to_string(), HeldTest { module, test, reads });
  }

  /// The test `name` holds what it gave, if it is bound in the current frame and holds one.
  pub fn held_test(&self, name: &str) -> Option<&HeldTest> {
    let last = self.frames.len() - 1;
    if self.resolve(name) != Some(last) {
      return None;
    }
    self.frames[last].held_tests.get(name)
  }

  /// Forgets what this path has gone through to the end (see `Frame::gone_through`): for one that
  /// leaves a loop, joined into where the next iteration starts.
  pub fn forget_gone_through(&mut self) {
    self.current_frame_mut().gone_through.clear();
  }

  /// Records that variable `name` is gone through here, `to_the_end` or perhaps not; whether some
  /// path to this point already went through it to the end (see `Frame::gone_through`).
  /// Whether this path has gone through what `name` holds to the end (see `Frame::gone_through`).
  pub fn name_gone_through(&self, name: &str) -> bool {
    self.current_frame().gone_through.contains(name)
  }

  /// This path has not, after all, gone through what `name` holds to the end: a test that may
  /// have stopped early is known here to have.
  pub fn forget_name_gone_through(&mut self, name: &str) {
    self.current_frame_mut().gone_through.remove(name);
  }

  pub fn note_name_gone_through(&mut self, name: &str, to_the_end: bool) -> bool {
    let frame = self.current_frame_mut();
    let again = frame.gone_through.contains(name);
    if to_the_end {
      frame.gone_through.insert(name.to_string());
    }
    again
  }

  /// Notes that this path changed the size of `object`, which a loop is going through.
  pub fn note_resized(&mut self, object: ObjId, change: Resized) {
    let changes = Rc::make_mut(&mut self.resized).entry(object).or_default();
    if !changes.contains(&change) {
      changes.push(change);
    }
  }

  /// Forgets the changes of size of `object` on this path: a loop's step over it begins.
  pub fn forget_resized(&mut self, object: ObjId) {
    if self.resized.contains_key(&object) {
      Rc::make_mut(&mut self.resized).remove(&object);
    }
  }

  /// The changes of size of `object` on this path since the loop over it began its step.
  pub fn resized(&self, object: ObjId) -> &[Resized] {
    self.resized.get(&object).map_or(&[], Vec::as_slice)
  }

  /// Drops the note that `name` was narrowed against its annotation on this path.
  pub fn forget_contrary(&mut self, name: &str) {
    self.current_frame_mut().contrary.shift_remove(name);
  }

  /// The classes variable `name` holds a name of, if this path knows (see `Frame::named_from`).
  pub fn named_from(&self, name: &str) -> Option<&Vec<Ty>> {
    self.current_frame().named_from.get(name)
  }

  /// On this path, variable `name` holds a string that is not an attribute of class `class`
  /// (see `Frame::lacking`).
  /// On this path, `isinstance` found that the object `name` holds is (`truth`) or is not an
  /// object of the project's class `class` (see `Frame::class_tests`). Kept with the frame the
  /// name is bound in, so that binding it again forgets it.
  pub fn note_class_test(&mut self, name: &str, class: usize, truth: bool) {
    let Some(index) = self.resolve(name) else {
      return;
    };
    let frame = &mut self.frames[index];
    let found = frame.class_tests.entry(name.to_string()).or_default();
    if !found.contains(&(class, truth)) {
      found.push((class, truth));
    }
  }

  /// On this path, a test found that what `name` holds, which is not known, is not `None` (see
  /// `Frame::not_none`).
  pub fn note_not_none(&mut self, name: &str) {
    let Some(index) = self.resolve(name) else {
      return;
    };
    if self.is_not_none(name) {
      return;
    }
    if let Some((name, _)) = self.frames[index].vars.get_key_value(name) {
      let name = name.clone();
      self.frames[index].not_none.push(name);
    }
  }

  /// Whether [`Scope::note_not_none`] was said of `name`, and still holds.
  pub fn is_not_none(&self, name: &str) -> bool {
    self
      .resolve(name)
      .is_some_and(|index| self.frames[index].not_none.iter().any(|held| **held == *name))
  }

  /// Whether code not followed can reach variable `name` of the innermost frame.
  pub fn is_volatile_here(&self, name: &str) -> bool {
    self.current_frame().volatile.contains_key(name)
  }

  /// [`Scope::note_class_test`], where `isinstance` found it to be an object of `class`, which is not
  /// one of the project's, or not yet.
  pub fn note_stub_test(&mut self, name: &str, class: TestedClass) {
    if let Some(index) = self.resolve(name) {
      self.frames[index].stub_tests.insert(name.to_string(), class);
    }
  }

  /// The class noted by [`Scope::note_stub_test`] for the object `name` holds.
  pub fn stub_test(&self, name: &str) -> Option<&TestedClass> {
    self
      .resolve(name)
      .and_then(|index| self.frames[index].stub_tests.get(name))
  }

  /// `to` was bound to what `from` holds: the same object, of which the same was found.
  pub fn copy_class_tests(&mut self, from: &str, to: &str) {
    if let Some(class) = self.stub_test(from).cloned() {
      self.note_stub_test(to, class);
    }
    let found = self.class_tests(from).to_vec();
    for (class, truth) in found {
      self.note_class_test(to, class, truth);
    }
  }

  /// What `isinstance` tests on this path found of the object `name` holds.
  pub fn class_tests(&self, name: &str) -> &[(usize, bool)] {
    self
      .resolve(name)
      .and_then(|index| self.frames[index].class_tests.get(name))
      .map_or(&[], Vec::as_slice)
  }

  pub fn note_lacking(&mut self, name: &str, class: usize) {
    self.current_frame_mut().lacking.insert((name.to_string(), class));
  }

  /// Whether, on this path, variable `name` holds a string that is not an attribute of class
  /// `class`.
  pub fn lacking(&self, name: &str, class: usize) -> bool {
    self.current_frame().lacks(name, class)
  }

  /// Whether, on this path, the object `name` holds was asked whether it has `attr`, and did.
  pub fn is_guarded(&self, name: &str, attr: &str) -> bool {
    let alias = self.alias_of(name);
    let name = alias.as_deref().unwrap_or(name);
    self
      .current_frame()
      .guarded
      .iter()
      .any(|(guarded, held)| guarded == name && held == attr)
  }

  pub fn guard(&mut self, name: &str, attr: Option<&str>) {
    let alias = self.alias_of(name);
    let name = alias.as_deref().unwrap_or(name);
    let attr = attr.unwrap_or(ANY_ATTR).to_string();
    self
      .current_frame_mut()
      .guarded
      .insert((name.to_string(), attr));
  }

  /// The duck constraint of open parameter `name`, created if the parameter is unconstrained.
  /// `None` when the parameter cannot take further attribute requirements on this path.
  fn open_duck(&mut self, name: &str) -> Option<&mut IndexMap<crate::ty::RcStr, DuckAttr>> {
    // Looked at first, so that a frame other copies of the scope share is not copied for
    // nothing.
    let frame = self.current_frame();
    if !frame.open_params.contains(name) || !frame.vars.get(name).is_some_and(could_be_duck) {
      return None;
    }
    let ty = self.current_frame_mut().vars.get_mut(name)?;
    match ty {
      Ty::External => *ty = Ty::Duck(IndexMap::default()),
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
  /// `name` is a parameter still collecting constraints, and whether the read requires it of the
  /// caller; `None` otherwise.
  pub fn constrain_param(&mut self, name: &str, attr: &str) -> Option<(Ty, bool)> {
    let alias = self.alias_of(name);
    let name = alias.as_deref().unwrap_or(name);
    if self.is_open_param(name) && self.current_frame().is_guarded(name, attr) {
      return Some((Ty::External, false));
    }
    let tainted = self.current_frame().tainted.contains(name);
    // Read already, and as required as it would be now: nothing to record.
    if let Some(Ty::Duck(attrs)) = self.current_frame().vars.get(name)
      && let Some(entry) = attrs.get(attr)
      && (entry.required || tainted)
      && self.current_frame().open_params.contains(name)
    {
      return Some((entry.ty.clone(), !tainted));
    }
    let attrs = self.open_duck(name)?;
    let entry = attrs.entry(attr.into()).or_insert(DuckAttr {
      ty: Ty::External,
      required: !tainted,
    });
    if !tainted {
      entry.required = true;
    }
    Some((entry.ty.clone(), !tainted))
  }

  /// Records that parameter `name` has been handed to code that may set attributes on it.
  /// Returns whether `name` is a parameter still collecting constraints.
  pub fn taint(&mut self, name: &str) -> bool {
    let alias = self.alias_of(name);
    let name = alias.as_deref().unwrap_or(name);
    let open = self.is_open_param(name);
    if open {
      self.current_frame_mut().tainted.insert(name.to_string());
    }
    open
  }

  /// Records that the body being inferred uses `name.attr` in a way that requires it to be
  /// `required` (for instance, calls it), joining that with what earlier uses required. Returns whether
  /// `name` is a parameter that can take the requirement.
  pub fn constrain_param_as(&mut self, name: &str, attr: &str, required: Ty) -> bool {
    let alias = self.alias_of(name);
    let name = alias.as_deref().unwrap_or(name);
    if !self.is_open_param(name) || self.current_frame().is_guarded(name, attr) {
      return false;
    }
    let Some(attrs) = self.open_duck(name) else {
      return false;
    };
    let entry = attrs.entry(attr.into()).or_insert(DuckAttr {
      ty: Ty::External,
      required: true,
    });
    entry.required = true;
    entry.ty = match &entry.ty {
      Ty::External => required,
      earlier => Ty::union([earlier.clone(), required]),
    };
    true
  }

  /// Records that the body being inferred iterates over parameter `name`, each element being
  /// required to meet `element`. Returns whether `name` is a parameter that can take the
  /// requirement.
  pub fn constrain_param_elements(&mut self, name: &str, element: &Ty) -> bool {
    let alias = self.alias_of(name);
    let name = alias.as_deref().unwrap_or(name);
    if self.current_frame().is_guarded(name, ITER) || self.open_duck(name).is_none() {
      return false;
    }
    let frame = self.current_frame_mut();
    if let Some(constraint) = frame.vars.get_mut(name) {
      *constraint = std::mem::replace(constraint, Ty::External).requiring_elements(element);
    }
    true
  }

  /// Starts collecting what a loop over parameter `of` requires of its elements, through the
  /// loop variable `element`. Returns `false`, leaving everything as it was, if `of` cannot
  /// take the requirement.
  /// `early` when the loop may stop before the last element: what the body requires of one
  /// is not then required of every one, though the loop variable still collects it.
  pub fn open_element(&mut self, of: &str, element: &str, early: bool) -> bool {
    let alias = self.alias_of(of);
    let of = alias.as_deref().unwrap_or(of);
    // Not when the loop variable is itself a parameter of the function: its own constraint
    // would be lost.
    let frame = self.current_frame();
    let own_param = frame.is_param(element) && !frame.elements.contains_key(element);
    if of == element || own_param || !self.constrain_param_elements(of, &Ty::Never) {
      return false;
    }
    let frame = self.current_frame_mut();
    frame.aliases.shift_remove(element);
    set_var(&mut frame.vars, element, Ty::External);
    frame.unbound.shift_remove(element);
    frame.open_params.insert(element.to_string());
    frame.closed_params.shift_remove(element);
    frame.guarded.retain(|(guarded, _)| guarded != element);
    frame.lacking.retain(|(lacking, _)| lacking != element);
    frame.named_from.shift_remove(element);
    frame.contrary.shift_remove(element);
    frame.gone_through.remove(element);
    frame.forget_held(element);
    frame.elements.insert(element.to_string(), of.to_string());
    if early {
      frame.stops_early.insert(element.to_string());
    } else {
      frame.stops_early.remove(element);
    }
    true
  }

  /// Ends what [`Scope::open_element`] started on this path: what the loop variable collected
  /// becomes a requirement on the elements of the parameter it came from.
  pub fn close_element(&mut self, element: &str) {
    let frame = self.current_frame_mut();
    let Some(of) = frame.elements.get(element).cloned() else {
      return;
    };
    let required = if frame.stops_early.remove(element) {
      Ty::External
    } else {
      frame.param_constraint(element)
    };
    frame.elements.shift_remove(element);
    frame.unalias_all(element);
    frame.open_params.remove(element);
    frame.closed_params.shift_remove(element);
    // After the loop it is an ordinary variable holding some element.
    set_var(&mut frame.vars, element, Ty::External);

    let constraint = match frame.closed_params.get_mut(&of) {
      Some(closed) => Some(closed),
      None => frame.vars.get_mut(of.as_str()),
    };
    if let Some(constraint) = constraint {
      *constraint = std::mem::replace(constraint, Ty::External).requiring_elements(&required);
    }
  }

  /// Passing open parameter `name` to a function that requires `required` makes those
  /// requirements this function's too. Returns whether all of them became so.
  pub fn propagate_constraint(
    &mut self,
    name: &str,
    required: &IndexMap<crate::ty::RcStr, DuckAttr>,
  ) -> bool {
    let alias = self.alias_of(name);
    let name = alias.as_deref().unwrap_or(name);
    if !self.is_open_param(name) {
      return false;
    }
    let guarded: Vec<bool> = required
      .keys()
      .map(|attr| self.current_frame().is_guarded(name, attr))
      .collect();
    let all = !guarded.contains(&true);
    let Some(attrs) = self.open_duck(name) else {
      return false;
    };
    for ((attr, required), guarded) in required.iter().zip(guarded) {
      if guarded {
        continue;
      }
      let entry = attrs.entry(attr.clone()).or_insert(DuckAttr {
        ty: Ty::External,
        required: false,
      });
      entry.required |= required.required;
      if entry.ty == Ty::External {
        entry.ty = required.ty.clone();
      }
    }
    all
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

  /// Keeps `frame`, the frame of the function run with this activation as it ended, for the
  /// functions it defined. They all refer to this one copy, and to the enclosing function's
  /// in the same way, so what one of them changes the others see. `rebound` is what they
  /// declare `nonlocal` (see [`Closed::rebound`]).
  pub fn close_over(&mut self, activation: u32, frame: Frame, rebound: &[String]) {
    let enclosing = self.frames[1..]
      .iter()
      .rev()
      .find(|frame| frame.kind != FrameKind::Class);
    let kept = Closed {
      frame: Shared::new(frame),
      parent: enclosing.map(|frame| frame.activation),
      // A run that stands for several (one of each pass of a loop) may have been kept before.
      rebound: match self.closed.get(activation) {
        Some(before) => either(&before.rebound, rebound),
        None => either(rebound, &[]),
      },
    };
    self.keep_closed(activation, kept);
    self.touch(activation);
  }

  /// Leaves the scope a function is called from for the one it was defined in: the module
  /// `module`, and above that the frames of the function runs enclosing its definition, from
  /// `home` outwards. Each is either still in progress, in which case it and everything
  /// outside it is already here, or was kept by [`Scope::close_over`], or is still in progress
  /// below a call that hid it (a closure called back by code its definition is not in: 4.2.2,
  /// its free names are those of the run it was defined in, whoever calls it). Returns
  /// `false`, changing nothing, if one is none of these: the function was defined in a
  /// function whose frames cannot be reached from here. Restore with [`Scope::exit_call`].
  pub fn enter_call(&mut self, module: usize, home: u32, home_is_module: bool) -> bool {
    let mut keep = 1;
    // Runs not here, innermost first: ended, or hidden at this place of `hidden`.
    let mut ended: Vec<(u32, Option<(usize, usize)>)> = Vec::new();
    let mut enclosing = (!home_is_module).then_some(home);
    while let Some(activation) = enclosing {
      let live = (module == self.current_module)
        .then(|| {
          self
            .frames
            .iter()
            .rposition(|frame| frame.is_run(activation))
        })
        .flatten();
      if let Some(index) = live {
        keep = index + 1;
        break;
      }
      if let Some(kept) = self.closed.get(activation) {
        ended.push((activation, None));
        enclosing = kept.parent;
        continue;
      }
      let hidden = self.hidden.iter().enumerate().rev().find_map(|(at, hidden)| {
        hidden
          .frames
          .iter()
          .rposition(|frame| frame.is_run(activation))
          .map(|index| (at, index))
      });
      let Some((at, index)) = hidden else {
        return false;
      };
      ended.push((activation, Some((at, index))));
      enclosing = self.hidden[at].frames[index].parent;
    }
    ended.reverse();

    let callers = self.frames.split_off(keep);
    let frames: Vec<Shared> = ended
      .iter()
      .map(|(activation, hidden)| match hidden {
        Some((at, index)) => self.hidden[*at].frames[*index].clone(),
        None => self.closed.get(*activation).expect("kept, as found above").frame.clone(),
      })
      .collect();
    self.hidden.push(Rc::new(Hidden {
      keep,
      frames: callers,
      module: self.current_module,
      ended,
    }));
    self.switch_module(module);
    self.frames.extend(frames);
    true
  }

  pub fn exit_call(&mut self) {
    let hidden = self.hidden.pop().expect("exit_call follows enter_call");
    let Hidden {
      keep,
      frames: callers,
      module,
      ended,
    } = Rc::unwrap_or_clone(hidden);
    // What the call did to the variables it closes over stays done.
    let frames: Vec<Shared> = self.frames.drain(keep..).collect();
    if !ended.is_empty() {
      for ((activation, hidden), frame) in ended.iter().zip(frames) {
        match hidden {
          Some((at, index)) => Rc::make_mut(&mut self.hidden[*at]).frames[*index] = frame,
          None => {
            if let Some(kept) = self.closed.get_mut(*activation) {
              kept.frame = frame;
            }
          }
        }
      }
      for (activation, _) in ended {
        self.touch(activation);
      }
    }
    self.switch_module(module);
    self.frames.extend(callers);
  }

  /// The module-level state of `module` as it is now, to compare against later.
  pub fn snapshot_module(&self, module: usize) -> Option<ModuleSnapshot> {
    let frame = if module == self.current_module {
      self.frames.first()
    } else {
      self.modules.get(module)
    };
    frame.cloned().map(ModuleSnapshot)
  }

  /// Every module's module-level state as it is now, to compare against later (see
  /// [`Scope::module_writes_since`]). Shared, not copied.
  pub fn snapshot_modules(&self) -> ModulesSnapshot {
    ModulesSnapshot {
      frames: self.modules.clone(),
      current: self.current_module,
      current_frame: self.frames.first().cloned(),
    }
  }

  fn module_frame_now(&self, module: usize) -> Option<&Shared> {
    if module == self.current_module {
      self.frames.first()
    } else {
      self.modules.get(module)
    }
  }

  /// The module-level variables of modules other than `skip` that are not as they were in
  /// `before`, or, for a module that had not run then, as `ran` gives its namespace once its
  /// body ran: by module and name, what it held (`None` for nothing) and what it holds now. One
  /// no longer bound holds `Unknown`.
  pub fn module_writes_since(
    &self,
    before: &ModulesSnapshot,
    skip: usize,
    ran: impl Fn(usize) -> Option<ModuleSnapshot>,
    ran_since: &[usize],
    count: usize,
  ) -> Vec<((usize, String), Option<Ty>, Ty)> {
    let mut writes = Vec::new();
    for module in 0..count {
      if module == skip {
        continue;
      }
      let Some(now) = self.module_frame_now(module) else {
        continue;
      };
      // One that ran since, for the first time or again, holds what its body left there.
      let was = match before
        .frame(module)
        .filter(|_| !ran_since.contains(&module))
      {
        Some(was) => was.clone(),
        None => match ran(module) {
          Some(ran) => ran.0,
          None => continue,
        },
      };
      if now.same(&was) {
        continue;
      }
      for (name, value) in &now.vars {
        let held = was.vars.get(name);
        if held != Some(value) {
          writes.push(((module, name.to_string()), held.cloned(), value.clone()));
        }
      }
      for (name, held) in &was.vars {
        if !now.vars.contains_key(name) {
          writes.push(((module, name.to_string()), Some(held.clone()), Ty::External));
        }
      }
    }
    writes
  }

  /// The module-level variables of `module` that are not as they were in `snapshot`.
  pub fn module_changes(&self, module: usize, snapshot: &ModuleSnapshot) -> Vec<String> {
    let Some(now) = self.module_frame_now(module) else {
      return Vec::new();
    };
    if now.same(&snapshot.0) {
      return Vec::new();
    }
    let mut changed: Vec<String> = now
      .vars
      .iter()
      .filter(|(name, value)| snapshot.0.vars.get(*name) != Some(*value))
      .map(|(name, _)| name.to_string())
      .collect();
    changed.extend(
      snapshot
        .0
        .vars
        .keys()
        .filter(|name| !now.vars.contains_key(*name))
        .map(|name| name.to_string()),
    );
    changed
  }

  /// Puts `module`'s module-level state back as it was in `snapshot`.
  pub fn put_back_module(&mut self, module: usize, snapshot: &ModuleSnapshot) {
    if module == self.current_module {
      if let Some(frame) = self.frames.first_mut() {
        *frame = snapshot.0.clone();
      }
    } else if self.modules.get(module).is_some() {
      self.modules.insert(module, snapshot.0.clone());
    }
  }

  /// Gives module `module` the module-level state in `snapshot`, whether or not it has run
  /// since it was taken.
  pub fn restore_module(&mut self, module: usize, snapshot: &ModuleSnapshot) {
    if module == self.current_module {
      if let Some(frame) = self.frames.first_mut() {
        *frame = snapshot.0.clone();
      }
    } else {
      self.modules.insert(module, snapshot.0.clone());
    }
  }

  /// Forgets every module-level variable of `module` that is not as it was in `snapshot`.
  pub fn forget_module_changes(&mut self, module: usize, snapshot: &ModuleSnapshot) {
    let frame = if module == self.current_module {
      self.frames.first_mut()
    } else {
      self.modules.get_mut(module)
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
        *ty = Ty::External;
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
  unbound: Option<Unbound>,
}

/// The module-level state of a module at some point; see [`Scope::snapshot_module`].
#[derive(Clone)]
pub struct ModuleSnapshot(Shared);

/// The module-level state of every module at some point; see [`Scope::snapshot_modules`].
pub struct ModulesSnapshot {
  frames: ModuleFrames,
  current: usize,
  current_frame: Option<Shared>,
}

impl ModulesSnapshot {
  fn frame(&self, module: usize) -> Option<&Shared> {
    match module == self.current {
      true => self.current_frame.as_ref(),
      false => self.frames.get(module),
    }
  }
}

/// What a call can read of the program state besides the store, as it was: the frames of the
/// modules, the frames of its callers (which a closure it calls may change, seen or hidden),
/// what closures kept, and what was written on classes. Shared, not copied, so that a state
/// that was never changed is the very same.
pub struct World {
  frames: Vec<Shared>,
  hidden: Vec<Rc<Hidden>>,
  modules: Vec<Rc<Vec<Option<Shared>>>>,
  closed: SharedMap<Closed>,
  class_attrs: Rc<std::collections::BTreeMap<(usize, String), Ty>>,
  current_module: usize,
  forgetting: bool,
}

impl Scope {
  /// The state besides the store, as a call is about to begin.
  pub fn world(&self) -> World {
    World {
      frames: self.frames.clone(),
      hidden: self.hidden.clone(),
      modules: self.modules.groups.clone(),
      closed: self.closed.clone(),
      class_attrs: self.class_attrs.clone(),
      current_module: self.current_module,
      forgetting: self.forgetting,
    }
  }

  /// Whether the state besides the store is what `world` was: the same frames of modules, the
  /// same closures kept, and the same attributes written on classes; and if `callers`, the same
  /// frames of the callers, seen or hidden, which only a closure can reach.
  pub fn is_world(&self, world: &World, callers: bool) -> bool {
    let same_frame = |a: &Shared, b: &Shared| a.same(b) || a == b;
    let same_frames = |a: &[Shared], b: &[Shared]| {
      a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_frame(a, b))
    };
    self.current_module == world.current_module
      && self.forgetting == world.forgetting
      && same_frame(&self.frames[0], &world.frames[0])
      && (!callers
        || (same_frames(&self.frames, &world.frames)
          && self.hidden.len() == world.hidden.len()
          && self
            .hidden
            .iter()
            .zip(&world.hidden)
            .all(|(a, b)| Rc::ptr_eq(a, b) || same_frames(&a.frames, &b.frames))))
      && self.closed == world.closed
      && (Rc::ptr_eq(&self.class_attrs, &world.class_attrs)
        || *self.class_attrs == *world.class_attrs)
      && self.modules.groups.len() == world.modules.len()
      && self
        .modules
        .groups
        .iter()
        .zip(&world.modules)
        .all(|(a, b)| Rc::ptr_eq(a, b) || a == b)
  }
}
