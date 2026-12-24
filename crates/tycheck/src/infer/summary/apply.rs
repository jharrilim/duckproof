//! Applying a summary to a call that is not followed.
//!
//! The summary of the function called is resolved against what the call was handed: each place
//! becomes the values it holds now, each call in it the functions it reaches, whose summaries
//! are resolved in turn against what they are handed (one *context* per function, holding what
//! any call of it in this application is handed). What a call returns, what an attribute may
//! be set to and what a collection may be given are gathered until nothing grows; only then is
//! anything done to the state, so what is resolved is what holds before the call. Effects are
//! applied as *may* happen: an attribute set keeps what it held as one possibility, a changed
//! collection keeps what it held and gains what it may be given, and nothing is reported of
//! either. A function without a summary is code not followed in its context, as before.

use crate::hash::HashMap;
use std::rc::Rc;

use hir::ParamKind;

use super::{Callee, Effect, Held, HeldPlace, MUTATING_METHODS, Node, Root, Site, Step, Summary};
use crate::infer::TyCheck;
use crate::ty::{FuncId, ObjectKind, ObjectRef, Ty};

/// How many functions one application may reach before it is given up on, and the call is
/// handled as code not followed.
const MAX_CONTEXTS: usize = 256;

/// How many times the contexts are gone through for what they are handed to settle.
const MAX_ROUNDS: usize = 8;

/// How many applications of one function's summary are kept, to be given again.
const MAX_CACHED: usize = 4;

/// An application of a summary, kept: what it was handed, what it read of the state and what
/// it found there, what it did and what it gave. Handed the same, and reading the same, it
/// would do and give the same.
pub(in crate::infer) struct Applied {
  args: Vec<Ty>,
  positional: Vec<Ty>,
  keywords: Vec<(String, Ty)>,
  /// What the objects it read held (of which `reads` says which).
  heap: crate::heap::Snapshot,
  class_attrs: crate::scope::ClassAttrs,
  reads: Reads,
  /// What the names outside the functions it reached held.
  free: HashMap<(FuncId, String), Vec<Ty>>,
  /// What it did, each with the function whose summary said so.
  ops: Vec<(FuncId, Op)>,
  result: Ty,
}

/// How a class stood: how many times it was changed, and whether it was replaced, handed on,
/// changed in the project or given attributes not known.
type ClassMark = (u32, bool, bool, bool, bool);

/// What an application read of the state, besides the names outside the functions.
#[derive(Default)]
struct Reads {
  objects: Vec<crate::ty::ObjId>,
  classes: Vec<(usize, ClassMark)>,
  /// Attributes read of what is not an object (a module, a class), with what was found.
  lookups: Vec<(Ty, String, Option<Ty>)>,
  /// The functions reached, and whether each had a summary to go on.
  functions: Vec<(FuncId, bool)>,
  class_reassigned: bool,
  /// What code run so far may have assigned on classes, as of the application.
  assigned_generation: u64,
}

/// A function as the application reaches it.
struct Context {
  func: FuncId,
  /// It may run at any time from now, not only during the call: what it would change is
  /// handed on instead.
  later: bool,
  summary: Option<Rc<Summary>>,
  /// What each parameter may be handed, in [`Root::Param`] order.
  params: Vec<Pool>,
  results: HashMap<Site, Pool>,
  returns: Pool,
  /// How many times anything had grown when it was last visited: until something has since, there is
  /// nothing new to find.
  visited: Option<u64>,
  /// What each of its summary's [`Summary::nodes`] was last found to hold.
  known: std::cell::RefCell<Vec<Known>>,
  /// What the last visit of each of its summary's effects found, in their order, and then of what it
  /// returns.
  done: Vec<Done>,
}

/// What a node was found to hold, and what that went on: until one of those changes, it still does.
#[derive(Clone, Default)]
struct Known {
  values: Rc<Vec<Ty>>,
  /// How many times `values` changed; 0 until it is first worked out.
  version: u64,
  /// The version of the node it is a step from.
  from: u64,
  /// The pool it reads, and how many times that had grown.
  source: Option<(Source, u64)>,
  /// The visit of an effect (see [`Run::visit`]) in which it was last looked at, and how many times
  /// anything had grown then.
  seen: (u64, u64),
}

/// What a visit of an effect found it does, and what it went on: it need not be visited again while
/// none of that has grown.
#[derive(Default)]
struct Done {
  read: Vec<(Source, u64)>,
  ops: Vec<Op>,
}

/// A [`Pool`] an effect reads.
#[derive(Clone, Copy, PartialEq)]
enum Source {
  /// What any attribute of a name may be set to, by its number in [`Fields`].
  Field(usize),
  /// What any collection may be given.
  Items,
  /// A parameter of the function the effect is in, or what one of its operations gave.
  Param(usize),
  Result(Site),
  /// What the function of another context returns.
  Returns(usize),
}

impl Context {
  fn new(func: FuncId, later: bool, summary: Option<Rc<Summary>>, params: Vec<Ty>) -> Context {
    let nodes = summary.as_ref().map_or(0, |summary| summary.nodes.len());
    Context {
      func,
      later,
      summary,
      known: std::cell::RefCell::new(vec![Known::default(); nodes]),
      params: params.into_iter().map(|held| Pool { held, grew: 0 }).collect(),
      results: HashMap::default(),
      returns: Pool::default(),
      visited: None,
      done: Vec::new(),
    }
  }
}

/// What is done to the state once everything is resolved.
#[derive(Clone)]
enum Op {
  /// The attribute of the object may now hold the value.
  MayWrite(Ty, String, Ty),
  /// What the object holds may have changed, and it may now hold the values.
  Weaken(Ty, Ty),
  /// The value is handed to code not followed, for the reason given (see the constants below).
  Escape(Ty, &'static str),
  /// A function without a summary runs as code not followed, handed these.
  Unseen(FuncId, Vec<Ty>),
  /// What the function binds outside itself, or sets on classes, is not known.
  Rebinds(FuncId),
  /// See [`Target::Hook`].
  Hook(FuncId, Ty),
}

/// Why a call not followed, applied as its summary says, gives a value up (see [`Op::Escape`]).
const INSIDE: &str =
  "held inside something a call not followed made, as far as its summary says";
const HOOKED: &str = "written, in a call not followed, to an attribute a method of its class answers \
  (`__setattr__`, or a descriptor)";
const LATER: &str = "kept, in a call not followed, by code that may run later (a function kept or \
  handed on)";
const HANDED_ON: &str = "handed on, in a call not followed, as far as its summary says";
const NO_SUMMARY: &str = "handed, in a call not followed, to a function it reaches that has no \
  summary, which is taken as code not followed";
const MAY_WRITE: &str = "written to an attribute, in a call not followed, which may have \
  set it to this";
const WEAKEN: &str = "put in a collection, in a call not followed, which may have changed it";
const WRITTEN_TO_UNKNOWN: &str = "set on an object that is not known there (one the call \
  made, which a summary does not keep, or one given up on)";
const UNSEEN: &str = "handed, in a call not followed, to code its summary does not follow";

/// What a call in a summary reaches.
enum Target {
  /// A function of the project, handed the receiver first if there is one.
  Function(FuncId, Option<Ty>),
  /// A function of the project handed exactly these, before what the call writes out.
  With(FuncId, Vec<Ty>),
  /// Making an object of a class of the project: its `__init__`, if it has one.
  Construct(Option<FuncId>),
  /// A method of a list, set or dict: whether it changes it.
  Collection(Ty, bool),
  /// Code not followed, handed the arguments (and the receiver, for a method).
  Unseen(Option<Ty>),
  /// A method of the project that runs unseen, as a hook a read that is not followed runs:
  /// what the object reaches is forgotten.
  Hook(FuncId, Ty),
}

/// How setting an attribute on an object goes.
enum Written {
  Plain,
  /// A data descriptor's `__set__` is called.
  Set,
  /// The class hooks writes: code not followed is handed the object.
  Hooked,
}

/// What may be held in one of many places, gathered over the whole application.
struct Pool {
  held: Ty,
  /// How many times it grew.
  grew: u64,
}

impl Default for Pool {
  fn default() -> Pool {
    Pool { held: Ty::Never, grew: 0 }
  }
}

impl Pool {
  /// `new` may be held there as well; whether that is more than there was.
  fn add(&mut self, new: Ty) -> bool {
    let grew = grow(&mut self.held, new);
    self.grew += u64::from(grew);
    grew
  }
}

/// What any attribute of each name may be set to.
#[derive(Default)]
struct Fields {
  pools: Vec<Pool>,
  numbers: std::cell::RefCell<HashMap<String, usize>>,
}

impl Fields {
  fn number(&self, attr: &str) -> usize {
    let mut numbers = self.numbers.borrow_mut();
    if let Some(number) = numbers.get(attr) {
      return *number;
    }
    let number = numbers.len();
    numbers.insert(attr.to_string(), number);
    number
  }

  fn get_mut(&mut self, attr: &str) -> &mut Pool {
    let number = self.number(attr);
    if self.pools.len() <= number {
      self.pools.resize_with(number + 1, Pool::default);
    }
    &mut self.pools[number]
  }
}

struct Run {
  contexts: Vec<Context>,
  index: HashMap<(FuncId, bool), usize>,
  fields: Fields,
  /// What any collection may be given.
  items: Pool,
  grew: bool,
  overflow: bool,
  ops: Vec<Op>,
  /// What the names outside each function hold, as read so far: nothing changes them while
  /// the summaries are resolved.
  free: std::cell::RefCell<HashMap<(FuncId, String), Vec<Ty>>>,
  /// What has been read of the state.
  reads: std::cell::RefCell<Reads>,
  /// The pools the effect being visited has read so far, each with how many times it had grown when
  /// first read.
  read: std::cell::RefCell<Vec<(Source, u64)>>,
  /// How many effects have been visited.
  visit: u64,
  /// How many times anything grew.
  grown: u64,
}

impl Run {
  /// Something grew (or not): what places hold may have changed.
  fn note(&mut self, grew: bool) {
    if grew {
      self.grew = true;
      self.grown += 1;
    }
  }

  /// The pool `source` is in context `context`, if anything was ever put there.
  fn pool(&self, context: usize, source: &Source) -> Option<&Pool> {
    match source {
      Source::Field(number) => self.fields.pools.get(*number),
      Source::Items => Some(&self.items),
      Source::Param(index) => self.contexts[context].params.get(*index),
      Source::Result(site) => self.contexts[context].results.get(site),
      Source::Returns(called) => Some(&self.contexts[*called].returns),
    }
  }

  /// What `source` holds, as an effect of context `context` reads it.
  fn read(&self, context: usize, source: Source) -> &Ty {
    self.note_read(context, source);
    self.pool(context, &source).map_or(&Ty::Never, |pool| &pool.held)
  }

  /// The effect of context `context` being visited goes on what `source` holds, which has grown as
  /// many times as is returned.
  fn note_read(&self, context: usize, source: Source) -> u64 {
    let grew = self.pool(context, &source).map_or(0, |pool| pool.grew);
    let mut read = self.read.borrow_mut();
    if !read.iter().any(|(known, _)| *known == source) {
      read.push((source, grew));
    }
    grew
  }

  /// Whether nothing the effect of context `context` that found `done` read has grown since.
  fn holds(&self, context: usize, done: &Done) -> bool {
    done
      .read
      .iter()
      .all(|(source, grew)| self.pool(context, source).map_or(0, |pool| pool.grew) == *grew)
  }
}

/// `old` with `new` as another possibility; whether that is more than `old`.
fn grow(old: &mut Ty, new: Ty) -> bool {
  // Mostly it adds nothing: told without joining the two.
  let held = |member: &Ty| match &*old {
    Ty::Union(members) => members.contains(member),
    one => one == member,
  };
  let nothing_new = match &new {
    Ty::Never => true,
    Ty::Union(members) => members.iter().all(held),
    one => held(one),
  };
  if nothing_new {
    return false;
  }
  let merged = Ty::union([old.clone(), new]);
  if merged == *old {
    return false;
  }
  *old = merged;
  true
}

/// The values a type may be, one by one; those that are not objects, functions or classes the
/// checker follows are left out, but for `External` (what code not followed gives).
fn members(ty: &Ty, out: &mut Vec<Ty>) {
  match ty {
    Ty::Union(members) => members.iter().for_each(|member| members_of(member, out)),
    ty => members_of(ty, out),
  }
}

/// A function as an application needs it: which one it is. What it takes and returns is in its
/// summary, and copying them over and over is most of the work otherwise.
fn slim(ty: &Ty) -> Option<Ty> {
  match ty {
    Ty::Function { id, params, .. } if !params.is_empty() => Some(Ty::Function {
      id: *id,
      params: Vec::new().into(),
      ret: Ty::External.into(),
      dict: None,
    }),
    Ty::BoundMethod { receiver, function } => slim(function).map(|function| Ty::BoundMethod {
      receiver: receiver.clone(),
      function: Box::new(function),
    }),
    _ => None,
  }
}

fn members_of(ty: &Ty, out: &mut Vec<Ty>) {
  if let Some(slim) = slim(ty) {
    if !out.contains(&slim) {
      out.push(slim);
    }
    return;
  }
  match ty {
    Ty::Union(_) => members(ty, out),
    Ty::Ref(_)
    | Ty::Function { .. }
    | Ty::BoundMethod { .. }
    | Ty::Class { .. }
    | Ty::Module(_)
    | Ty::Tuple(_)
    | Ty::TupleOf(_)
    | Ty::Declared(_)
    | Ty::External
    | Ty::Stub(_)
    | Ty::StubInstance(..)
    | Ty::Callable { .. }
    | Ty::Duck(_)
    | Ty::Iterable(_)
    | Ty::Iterator(_)
    | Ty::Range(_)
      if !out.contains(ty) =>
    {
      out.push(ty.clone());
    }
    _ => {}
  }
}

/// How many values a list may hold and still be gone through faster than a set is asked.
const FEW: usize = 16;

/// A list of values, as [`members`] makes one, that is told whether it holds an object by a
/// set rather than by going through it once there are many: the values places resolve to are mostly
/// objects.
#[derive(Default)]
struct Members {
  list: Vec<Ty>,
  /// The objects in `list`, once there are more than [`FEW`] values in it.
  objects: crate::hash::HashSet<crate::ty::ObjId>,
}

fn object_id(ty: &Ty) -> Option<crate::ty::ObjId> {
  match ty {
    Ty::Ref(object) => Some(object.id),
    _ => None,
  }
}

impl Members {
  /// [`members`]: what `ty` may be, each value once.
  fn add(&mut self, ty: &Ty) {
    match ty {
      Ty::Union(items) => items.iter().for_each(|item| self.add(item)),
      Ty::Ref(object) => {
        let new = if self.list.len() <= FEW {
          !self.list.iter().any(|held| matches!(held, Ty::Ref(held) if held.id == object.id))
        } else {
          if self.objects.is_empty() {
            self.objects = self.list.iter().filter_map(object_id).collect();
          }
          self.objects.insert(object.id)
        };
        if new {
          self.list.push(ty.clone());
        }
      }
      ty => members_of(ty, &mut self.list),
    }
  }
}

fn is_collection(ty: &Ty) -> bool {
  matches!(
    ty,
    Ty::Ref(ObjectRef {
      kind: ObjectKind::List | ObjectKind::Set(_) | ObjectKind::Dict,
      ..
    }) | Ty::Tuple(_)
  )
}

impl TyCheck<'_> {
  /// The summary of function `func`'s body, if it has one; worked out once for each
  /// definition.
  pub(in crate::infer) fn summary_of_function(&mut self, func: FuncId) -> Option<Rc<Summary>> {
    let info = &self.functions[func];
    if info.altered || info.replaced {
      return None;
    }
    let def = info.def;
    let key = std::ptr::from_ref(def) as usize;
    if let Some(known) = self.summaries.get(&key) {
      return known.clone();
    }
    let module = &self.modules[info.module];
    let summary = super::summarize(module, def).map(Rc::new);
    self.summaries.insert(key, summary.clone());
    summary
  }

  /// A call of function `func`, handed `args` for its named parameters (the receiver first,
  /// for a method), and `extra_positional` and `extra_keywords` beyond them, that was not
  /// followed: what its summary says it may do is done, and what it may return is given back,
  /// as far as the summary says (the caller adds what the function is declared or inferred to
  /// return). `None`, having done nothing, if there is no summary to go on, or it reaches too
  /// much.
  pub(in crate::infer) fn apply_summary(
    &mut self,
    func: FuncId,
    args: Vec<Ty>,
    extra_positional: &[Ty],
    extra_keywords: &[(String, Ty)],
  ) -> Option<Ty> {
    crate::heap::giving_up_for(
      "changed by a call not followed, as far as its summary says (it was cut short or not followed)",
      || self.apply_summary_now(func, args, extra_positional, extra_keywords),
    )
  }

  /// [`TyCheck::apply_summary`], for the reason already given.
  fn apply_summary_now(
    &mut self,
    func: FuncId,
    args: Vec<Ty>,
    extra_positional: &[Ty],
    extra_keywords: &[(String, Ty)],
  ) -> Option<Ty> {
    if let Some((ops, result)) = self.applied_before(func, &args, extra_positional, extra_keywords)
    {
      for (by, op) in ops {
        self.apply_summary_op_of(by, op);
      }
      return Some(result);
    }
    let Some(summary) = self.summary_of_function(func) else {
      self.last_call.skipped_because = "it has no summary to go on";
      return None;
    };
    // What it reads is what holds now, before anything is done.
    let before = (self.scope.heap.clone(), self.scope.class_attrs());
    let key = (
      args.clone(),
      extra_positional.to_vec(),
      extra_keywords.to_vec(),
    );
    let count = self.def(func).params.len();
    let mut params = vec![Ty::Never; count + 2];
    for (param, arg) in params.iter_mut().zip(args) {
      *param = arg;
    }
    params[count] = Ty::union(extra_positional.iter().cloned().chain([Ty::Never]));
    params[count + 1] = Ty::union(
      extra_keywords
        .iter()
        .map(|(_, ty)| ty.clone())
        .chain([Ty::Never]),
    );
    let mut run = Run {
      contexts: vec![Context::new(func, false, Some(summary.clone()), params)],
      index: HashMap::from_iter([((func, false), 0)]),
      fields: Fields::default(),
      items: Pool::default(),
      grew: false,
      overflow: false,
      ops: Vec::new(),
      free: std::cell::RefCell::new(HashMap::default()),
      reads: std::cell::RefCell::new(Reads {
        class_reassigned: self.assigned.class_reassigned,
        assigned_generation: self.assigned.generation,
        ..Reads::default()
      }),
      read: std::cell::RefCell::default(),
      visit: 0,
      grown: 0,
    };
    let mut settled = false;
    let mut rounds = 0;
    for _ in 0..MAX_ROUNDS {
      rounds += 1;
      run.grew = false;
      // Each context keeps what it was found to do on its last visit, and is visited again only
      // when something it went on grew; when nothing grows, what they keep is what is done.
      // What is handed goes from a function to those it calls, found after it; what they
      // return comes back the other way. Going each way in turn, a chain of calls settles in
      // a few rounds whatever its length.
      if rounds % 2 == 1 {
        let mut context = 0;
        while context < run.contexts.len() {
          self.visit_summary(&mut run, context);
          if run.overflow {
            self.last_call.skipped_because = "its summary reaches more functions than it may";
            return None;
          }
          context += 1;
        }
      } else {
        for context in (0..run.contexts.len()).rev() {
          self.visit_summary(&mut run, context);
          if run.overflow {
            self.last_call.skipped_because = "its summary reaches more functions than it may";
            return None;
          }
        }
      }
      if !run.grew {
        settled = true;
        break;
      }
    }
    if !settled {
      self.last_call.skipped_because = "its summary did not settle within the rounds it is given";
      return None;
    }
    // What it returns: an object it gives back itself may be written through by the caller;
    // one it gives back inside something it made, the caller can reach only through that,
    // which is not followed.
    let (returned, inside) = self.resolve_parts(&run, 0, summary.returns.0.iter());
    let mut ops: Vec<(FuncId, Op)> = run
      .contexts
      .iter_mut()
      .flat_map(|context| {
        let by = context.func;
        std::mem::take(&mut context.done)
          .into_iter()
          .flat_map(|done| done.ops)
          .map(move |op| (by, op))
      })
      .collect();
    ops.extend(inside.into_iter().map(|value| (func, Op::Escape(value, INSIDE))));
    let mut values = Vec::new();
    members(&returned, &mut values);
    let returned: Vec<Ty> = values
      .into_iter()
      .filter(|value| matches!(value, Ty::Ref(_)))
      .collect();
    let result = if returned.is_empty() {
      Ty::Never
    } else {
      Ty::lost(returned)
    };
    // Kept, with what it read: the names outside the functions it reached (a closure's
    // variables among them, as the place it was applied sees them) are in `free`.
    {
      let mut reads = run.reads.into_inner();
      reads.objects.sort_unstable();
      reads.objects.dedup();
      let entries = self.summary_cache.entry(func).or_default();
      if entries.len() == MAX_CACHED {
        entries.remove(0);
      }
      entries.push(Applied {
        args: key.0,
        positional: key.1,
        keywords: key.2,
        heap: before.0.snapshot(&reads.objects),
        class_attrs: before.1,
        reads,
        free: run.free.into_inner(),
        ops: ops.clone(),
        result: result.clone(),
      });
    }
    for (by, op) in ops {
      self.apply_summary_op_of(by, op);
    }
    Some(result)
  }

  /// What applying the summary of `func` to these arguments did and gave last time, if what
  /// it read of the state is still what holds: applying it again would do and give the same.
  fn applied_before(
    &self,
    func: FuncId,
    args: &[Ty],
    extra_positional: &[Ty],
    extra_keywords: &[(String, Ty)],
  ) -> Option<(Vec<(FuncId, Op)>, Ty)> {
    let entries = self.summary_cache.get(&func)?;
    entries
      .iter()
      .rev()
      .find(|entry| {
        entry.args == args
          && entry.positional == extra_positional
          && entry.keywords == extra_keywords
          && self.reads_hold(entry)
      })
      .map(|entry| (entry.ops.clone(), entry.result.clone()))
  }

  /// The application reads what `value` holds, and its class.
  fn saw(&self, run: &Run, value: &Ty) {
    match value {
      Ty::Ref(object) => {
        run.reads.borrow_mut().objects.push(object.id);
        if let ObjectKind::Instance(class) = object.kind {
          self.saw_class(run, class);
        }
      }
      Ty::Class { id, .. } => self.saw_class(run, *id),
      Ty::Super { class, receiver } => {
        self.saw_class(run, *class);
        self.saw(run, receiver);
      }
      Ty::BoundMethod { receiver, .. } => self.saw(run, receiver),
      Ty::Union(members) => members.iter().for_each(|member| self.saw(run, member)),
      _ => {}
    }
  }

  /// The application reads what `class` and the classes it is made of hold.
  fn saw_class(&self, run: &Run, class: usize) {
    let mut reads = run.reads.borrow_mut();
    for member in &self.classes[class].mro {
      if !reads.classes.iter().any(|(seen, _)| seen == member) {
        reads.classes.push((*member, self.class_mark(*member)));
      }
    }
  }

  fn class_mark(&self, class: usize) -> ClassMark {
    let info = &self.classes[class];
    (
      info.patches,
      info.replaced,
      info.handed_on,
      info.changed_in_project,
      info.opaque,
    )
  }

  /// `value.attr`, as the application reads it.
  fn lookup_seen(&self, run: &Run, value: &Ty, attr: &str) -> Option<Ty> {
    self.saw(run, value);
    let found = self.lookup_attribute(value, attr);
    if !matches!(value, Ty::Ref(_)) {
      let lookup = (value.clone(), attr.to_string(), found.clone());
      run.reads.borrow_mut().lookups.push(lookup);
    }
    found
  }

  /// Whether what `applied` read of the state is still what holds.
  fn reads_hold(&self, applied: &Applied) -> bool {
    let reads = &applied.reads;
    let class_attrs = self.scope.class_attrs();
    reads.class_reassigned == self.assigned.class_reassigned
      && reads.assigned_generation == self.assigned.generation
      && (Rc::ptr_eq(&class_attrs, &applied.class_attrs) || class_attrs == applied.class_attrs)
      && reads
        .classes
        .iter()
        .all(|(class, mark)| self.class_mark(*class) == *mark)
      && reads.functions.iter().all(|(func, summarized)| {
        let info = &self.functions[*func];
        !(info.altered || info.replaced) == *summarized
      })
      && self.scope.heap.holds_as(&applied.heap)
      && reads
        .lookups
        .iter()
        .all(|(value, attr, found)| self.lookup_attribute(value, attr) == *found)
      && applied.free.iter().all(|((func, name), held)| {
        let mut now = Vec::new();
        members(
          &self.reached_name(*func, name).unwrap_or(Ty::External),
          &mut now,
        );
        now == *held
      })
  }

  fn summary_context(&mut self, run: &mut Run, func: FuncId, later: bool) -> usize {
    let later = later || self.def(func).is_deferred;
    if let Some(known) = run.index.get(&(func, later)) {
      return *known;
    }
    if run.contexts.len() >= MAX_CONTEXTS {
      run.overflow = true;
    }
    let summary = self.summary_of_function(func);
    run
      .reads
      .get_mut()
      .functions
      .push((func, summary.is_some()));
    let count = self.def(func).params.len();
    run.contexts.push(Context::new(
      func,
      later,
      summary,
      vec![Ty::Never; count + 2],
    ));
    run.note(true);
    let index = run.contexts.len() - 1;
    run.index.insert((func, later), index);
    index
  }

  /// What `places` hold, in context `context`.
  fn resolve_places(&self, run: &Run, context: usize, places: &Held) -> Vec<Ty> {
    self.resolve_each(run, context, places.0.iter())
  }

  /// [`TyCheck::resolve_places`], of the places `places` gives, in its order.
  fn resolve_each<'p>(
    &self,
    run: &Run,
    context: usize,
    places: impl Iterator<Item = &'p HeldPlace>,
  ) -> Vec<Ty> {
    let ctx = &run.contexts[context];
    let Some(summary) = &ctx.summary else {
      return Vec::new();
    };
    let known = &mut *ctx.known.borrow_mut();
    let mut out = Members::default();
    for place in places {
      self.resolve_node(run, context, &summary.nodes, known, place.node);
      for value in known[place.node].values.iter() {
        out.add(value);
      }
    }
    out.list
  }

  /// Brings what `known` says node `node` of context `context` holds up to date.
  fn resolve_node(
    &self,
    run: &Run,
    context: usize,
    nodes: &[Node],
    known: &mut [Known],
    node: usize,
  ) {
    let now = (run.visit, run.grown);
    if known[node].seen == now {
      return;
    }
    let from = match &nodes[node] {
      Node::Root(_) => 0,
      Node::Step(from, _) => {
        self.resolve_node(run, context, nodes, known, *from);
        known[*from].version
      }
    };
    let this = &mut known[node];
    this.seen = now;
    if this.version > 0 && this.from == from {
      let grew = |(source, _)| run.note_read(context, source);
      if this.source.is_none_or(|read| grew(read) == read.1) {
        return;
      }
    }
    let mut found = Members::default();
    let source = match &nodes[node] {
      Node::Root(root) => self.resolve_root(run, context, root, &mut found),
      Node::Step(from, step) => self.resolve_step(run, &known[*from].values, step, &mut found),
    };
    let this = &mut known[node];
    this.from = from;
    this.source = source.map(|source| {
      found.add(run.read(context, source));
      (source, run.note_read(context, source))
    });
    if this.version == 0 || *this.values != found.list {
      this.values = Rc::new(found.list);
      this.version += 1;
    }
  }

  /// What `root` holds, added to `found`; what the pool returned holds comes after it.
  fn resolve_root(
    &self,
    run: &Run,
    context: usize,
    root: &Root,
    found: &mut Members,
  ) -> Option<Source> {
    match root {
      Root::Param(index) => return Some(Source::Param(*index)),
      Root::Result(site) => return Some(Source::Result(*site)),
      Root::Free(name) => {
        let func = run.contexts[context].func;
        let mut free = run.free.borrow_mut();
        let held = free.entry((func, name.clone())).or_insert_with(|| {
          let mut held = Vec::new();
          members(&self.reached_name(func, name).unwrap_or(Ty::External), &mut held);
          held
        });
        held.iter().for_each(|value| found.add(value));
      }
      Root::New(_) => {}
      Root::Unknown => found.add(&Ty::External),
    }
    None
  }

  /// What `values` reach through `step`, added to `found`; what the pool returned holds comes after
  /// it.
  fn resolve_step(
    &self,
    run: &Run,
    values: &[Ty],
    step: &Step,
    found: &mut Members,
  ) -> Option<Source> {
    match step {
      Step::Attr(attr) => {
        for value in values {
          if let Some(held) = self.lookup_seen(run, value, attr) {
            found.add(&held);
          }
        }
        Some(Source::Field(run.fields.number(attr)))
      }
      // The items of a list, set, dict or tuple, as they are or as the call may have made them.
      // An object's items are what its `__iter__` or `__getitem__` gives, which the summary
      // calls for.
      Step::Item => {
        let mut collection = false;
        for value in values {
          found.add(value);
          if is_collection(value) {
            collection = true;
            self.saw(run, value);
            if self.scope.heap.is_declared(value) {
              self.relied.on_declared.set(true);
            }
            let mut held = Vec::new();
            self.scope.heap.objects_loaded(value, &mut held);
            for object in held {
              found.add(&Ty::Ref(object));
            }
            // A class among them is no object of the store, but is changed as one is.
            let items = match self.load(value) {
              Ty::Dict { key, value, .. } => Ty::union([*key, *value]),
              Ty::List(item, _) | Ty::Set(_, item, _) | Ty::TupleOf(item) => *item,
              Ty::Tuple(items) => Ty::union(items),
              _ => Ty::Never,
            };
            let mut classes = Vec::new();
            members(&items, &mut classes);
            classes.retain(|item| matches!(item, Ty::Class { .. }));
            classes.iter().for_each(|class| found.add(class));
          }
        }
        collection.then_some(Source::Items)
      }
      Step::Deep => {
        for value in values {
          found.add(value);
          self.saw(run, value);
          for object in self.scope.heap.reachable(value) {
            self.saw(run, &Ty::Ref(object));
            found.add(&Ty::Ref(object));
          }
        }
        Some(Source::Items)
      }
      // Not a step of a node (see [`Node::Step`]).
      Step::Inside => None,
    }
  }

  /// What `places` hold, as what the state may hold from now on: the values themselves, and
  /// those only inside something the function made, which are to be handed on instead.
  fn resolve_parts<'p>(
    &self,
    run: &Run,
    context: usize,
    places: impl Iterator<Item = &'p HeldPlace> + Clone,
  ) -> (Ty, Vec<Ty>) {
    let itself = self.resolve_each(run, context, places.clone().filter(|place| !place.inside));
    let itself = Ty::union(itself.into_iter().chain([Ty::Never]));
    let inside = self.resolve_each(run, context, places.filter(|place| place.inside));
    (itself, inside)
  }

  fn resolve_value(&self, run: &Run, context: usize, places: &Held) -> Ty {
    Ty::union(
      self
        .resolve_places(run, context, places)
        .into_iter()
        .chain([Ty::Never]),
    )
  }

  /// What calling `value` reaches.
  fn summary_callee(&self, run: &Run, value: &Ty, targets: &mut Vec<Target>) {
    self.saw(run, value);
    match value {
      Ty::Function { id, .. } => targets.push(Target::Function(*id, None)),
      Ty::BoundMethod { receiver, function } => match &**function {
        Ty::Function { id, .. } => targets.push(Target::Function(*id, Some((**receiver).clone()))),
        _ => targets.push(Target::Unseen(Some((**receiver).clone()))),
      },
      Ty::Class { id, .. } => {
        let init = self.class_attribute(*id, "__init__").cloned();
        // A `__new__` of the project that is followed runs with the class first, then the
        // `__init__` of what it makes may (data model 3.3.1).
        if let Some(Ty::Function { id: new, .. }) = self.followed_new(*id)
          && !init.as_ref().is_some_and(Ty::says_nothing)
        {
          targets.push(Target::Function(new, Some(value.clone())));
          let init = match init {
            Some(Ty::Function { id, .. }) => Some(id),
            _ => None,
          };
          targets.push(Target::Construct(init));
        } else if self.classes[*id].construction_unknown || init.as_ref().is_some_and(Ty::says_nothing) {
          targets.push(Target::Unseen(None));
        } else {
          let init = match init {
            Some(Ty::Function { id, .. }) => Some(id),
            _ => None,
          };
          targets.push(Target::Construct(init));
        }
      }
      Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) => match self.class_attribute(*class, "__call__") {
        Some(Ty::Function { id, .. }) => targets.push(Target::Function(*id, Some(value.clone()))),
        _ => targets.push(Target::Unseen(Some(value.clone()))),
      },
      // Calling a list, set or dict fails.
      Ty::Ref(_) | Ty::Tuple(_) | Ty::Module(_) => {}
      _ => targets.push(Target::Unseen(None)),
    }
  }

  /// What a call in the summary of context `context` reaches.
  fn summary_targets(&self, run: &Run, context: usize, callee: &Callee<Held>) -> Vec<Target> {
    let mut targets = Vec::new();
    match callee {
      Callee::Value(places) => {
        for value in self.resolve_places(run, context, places) {
          self.summary_callee(run, &value, &mut targets);
        }
      }
      Callee::Method { receiver, attr } => {
        for value in self.resolve_places(run, context, receiver) {
          if is_collection(&value) {
            let changes = MUTATING_METHODS.contains(&attr.as_str());
            targets.push(Target::Collection(value, changes));
            continue;
          }
          let Some(found) = self.lookup_seen(run, &value, attr) else {
            // There is no such method: the call fails.
            continue;
          };
          let mut methods = Vec::new();
          members(&found, &mut methods);
          for method in methods {
            match method {
              Ty::External => targets.push(Target::Unseen(Some(value.clone()))),
              method => self.summary_callee(run, &method, &mut targets),
            }
          }
        }
      }
      Callee::Implicit { receiver, name } => {
        for value in self.resolve_places(run, context, receiver) {
          if is_collection(&value) {
            targets.push(Target::Collection(value, MUTATING_METHODS.contains(name)));
            continue;
          }
          if let Ty::Ref(ObjectRef {
            kind: ObjectKind::Instance(class),
            ..
          }) = value
            && let Some(Ty::Function { id, .. }) = {
              self.saw(run, &value);
              self.class_attribute(class, name)
            }
          {
            targets.push(Target::Function(*id, Some(value.clone())));
          }
        }
      }
      Callee::Read { receiver, attr } => {
        for value in self.resolve_places(run, context, receiver) {
          self.summary_reads(run, &value, attr, &mut targets);
        }
      }
      Callee::Super {
        class,
        receiver,
        attr,
      } => {
        let classes: Vec<usize> = match class {
          Some(places) => self
            .resolve_places(run, context, places)
            .into_iter()
            .filter_map(|value| match value {
              Ty::Class { id, .. } => Some(id),
              _ => None,
            })
            .collect(),
          None => self.functions[run.contexts[context].func]
            .class
            .into_iter()
            .collect(),
        };
        if classes.is_empty() {
          targets.push(Target::Unseen(None));
        }
        for value in self.resolve_places(run, context, receiver) {
          for class in &classes {
            let through = Ty::Super {
              class: *class,
              receiver: Box::new(value.clone()),
            };
            let Some(found) = self.lookup_seen(run, &through, attr) else {
              continue;
            };
            let mut methods = Vec::new();
            members(&found, &mut methods);
            for method in methods {
              match method {
                // `object`'s, or one outside the project.
                Ty::External => targets.push(Target::Unseen(None)),
                method => self.summary_callee(run, &method, &mut targets),
              }
            }
          }
        }
      }
    }
    targets
  }

  /// The methods of the project that reading `attr` from `value` runs, as a followed read
  /// runs them: a property's getter, and a descriptor's `__get__` or `__getattr__` where the
  /// classes read as Python's rules say; otherwise the hooks there are, unseen.
  fn summary_reads(&self, run: &Run, value: &Ty, attr: &str, targets: &mut Vec<Target>) {
    self.saw(run, value);
    let Ty::Ref(ObjectRef {
      kind: ObjectKind::Instance(class),
      ..
    }) = value
    else {
      return;
    };
    let class = *class;
    if let Some(Ty::Function { id, .. }) = self.property_getter(value, attr) {
      targets.push(Target::Function(id, Some(value.clone())));
      return;
    }
    let name = Ty::Str(Some(attr.into()));
    if !super::super::is_dunder(attr) && self.reads_plainly(class) {
      let own = matches!(
        self.load(value),
        Ty::Instance { attrs, partial, .. } if partial || attrs.contains_key(attr)
      );
      match self.class_attribute(class, attr) {
        Some(Ty::Ref(
          descriptor @ ObjectRef {
            kind: ObjectKind::Instance(kind),
            ..
          },
        )) if {
          self.saw_class(run, *kind);
          self.reads_plainly(*kind)
        } =>
        {
          if let Some(Ty::Function { id, .. }) = self.class_attribute(*kind, "__get__") {
            let sets = ["__set__", "__delete__"]
              .iter()
              .any(|hook| self.class_attribute(*kind, hook).is_some());
            // What the object has itself comes first, unless the descriptor also sets.
            if !own || sets {
              let owner = Ty::Class {
                id: class,
                name: self.class_name(class).into(),
              };
              targets.push(Target::With(
                *id,
                vec![Ty::Ref(*descriptor), value.clone(), owner],
              ));
            }
          }
          return;
        }
        None if !own => {
          if let Some(Ty::Function { id, .. }) = self.class_attribute(class, "__getattr__") {
            targets.push(Target::With(*id, vec![value.clone(), name]));
          }
          return;
        }
        Some(Ty::Ref(_)) => {}
        _ => return,
      }
    }
    // Not followed: each hook runs unseen, given the object.
    let found = self.has_attribute(value, attr) == Some(true);
    let descriptor = self.classes[class]
      .mro
      .iter()
      .find_map(|base| self.classes[*base].attrs.get(attr))
      .and_then(|held| held.instance_class());
    if let Some(descriptor) = descriptor {
      self.saw_class(run, descriptor);
    }
    for (owner, hook) in [
      (Some(class), "__getattribute__"),
      ((!found).then_some(class), "__getattr__"),
      (descriptor, "__get__"),
    ] {
      if let Some(owner) = owner
        && let Some(Ty::Function { id, .. }) = self.class_attribute(owner, hook)
      {
        targets.push(Target::Hook(*id, value.clone()));
      }
    }
  }

  /// What the call of `target` from context `context` is handed, as what the target's
  /// context's parameters may be.
  #[allow(clippy::too_many_arguments)]
  fn hand_summary(
    &mut self,
    run: &mut Run,
    func: FuncId,
    later: bool,
    first: Vec<Ty>,
    positional: &[Ty],
    keywords: &[(String, Ty)],
    unknown: &Ty,
  ) -> Ty {
    let child = self.summary_context(run, func, later);
    let def = self.def(func);
    let count = def.params.len();
    let mut grew = false;
    let params = &mut run.contexts[child].params;
    for (index, value) in first
      .into_iter()
      .chain(positional.iter().cloned())
      .enumerate()
    {
      let slot = match def.params.get(index) {
        Some(param) if param.kind != ParamKind::KeywordOnly => index,
        _ => count,
      };
      grew |= params[slot].add(value);
    }
    for (name, value) in keywords {
      let slot = def
        .params
        .iter()
        .position(|param| param.name == *name && param.kind != ParamKind::PositionalOnly)
        .unwrap_or(count + 1);
      grew |= params[slot].add(value.clone());
    }
    if *unknown != Ty::Never {
      for param in params.iter_mut() {
        grew |= param.add(unknown.clone());
      }
    }
    // A parameter with a default may get it: what the `def` kept, or not known.
    let kept = &self.functions[func].defaults;
    let defaults: Vec<(usize, Ty)> = def
      .params
      .iter()
      .enumerate()
      .filter(|(_, param)| param.default.is_some())
      .map(|(index, _)| {
        let value = kept.get(index).cloned().flatten().unwrap_or(Ty::External);
        (index, value)
      })
      .collect();
    let params = &mut run.contexts[child].params;
    for (index, value) in defaults {
      grew |= params[index].add(value);
    }
    run.note(grew);
    run.read(child, Source::Returns(child)).clone()
  }

  /// Goes through the summary of context `context` once: what it hands to the functions it
  /// reaches, what its calls return and what it does. Of its effects, only those are gone through
  /// again for which something they went on has grown: any other would find the same.
  fn visit_summary(&mut self, run: &mut Run, context: usize) {
    if run.contexts[context].visited == Some(run.grown) {
      return;
    }
    run.contexts[context].visited = Some(run.grown);
    let func = run.contexts[context].func;
    let mut done = std::mem::take(&mut run.contexts[context].done);
    let Some(summary) = run.contexts[context].summary.clone() else {
      let handed = run.contexts[context].params.iter().map(|param| param.held.clone()).collect();
      let grew = run.contexts[context].returns.add(Ty::External);
      run.note(grew);
      let ops = vec![Op::Unseen(func, handed)];
      run.contexts[context].done = vec![Done { read: Vec::new(), ops }];
      return;
    };
    let first = done.is_empty();
    done.resize_with(summary.effects.len() + 1, Done::default);
    for (effect, done) in summary.effects.iter().map(Some).chain([None]).zip(&mut done) {
      if !first && run.holds(context, done) {
        continue;
      }
      run.read.get_mut().clear();
      run.visit += 1;
      run.ops.clear();
      match effect {
        Some(effect) => self.visit_effect(run, context, effect),
        None => {
          let returns = self.resolve_value(run, context, &summary.returns);
          let grew = run.contexts[context].returns.add(returns);
          run.note(grew);
          run.ops.push(Op::Rebinds(func));
        }
      }
      done.read = run.read.take();
      done.ops = std::mem::take(&mut run.ops);
    }
    run.contexts[context].done = done;
  }

  /// Goes through one effect of the summary of context `context`: see [`TyCheck::visit_summary`].
  fn visit_effect(&mut self, run: &mut Run, context: usize, tagged: &super::Tagged<Held>) {
    let later = run.contexts[context].later || tagged.later;
    match &tagged.effect {
      Effect::Write {
        object,
        attr,
        value,
      } => {
        let objects = self.resolve_places(run, context, object);
        let written = self.resolve_value(run, context, value);
        let grew = run.fields.get_mut(attr).add(written.clone());
        run.note(grew);
        let how = self.summary_write_hooks(run, &objects, attr, &written, later);
        let (itself, inside) = self.resolve_parts(run, context, value.0.iter());
        run.ops.extend(inside.into_iter().map(|value| Op::Escape(value, INSIDE)));
        for (object, how) in objects.into_iter().zip(how) {
          match how {
            // The descriptor's `__set__` does what it does, as a call.
            Written::Set => {}
            Written::Hooked => {
              run.ops.push(Op::Escape(object, HOOKED));
              run.ops.push(Op::Escape(itself.clone(), HOOKED));
            }
            Written::Plain if later => run.ops.push(Op::Escape(object, LATER)),
            Written::Plain => {
              run
                .ops
                .push(Op::MayWrite(object, attr.clone(), itself.clone()));
            }
          }
        }
        if later {
          run.ops.push(Op::Escape(itself, LATER));
        }
      }
      Effect::Mutate { object, stored } => {
        let objects = self.resolve_places(run, context, object);
        let given = self.resolve_value(run, context, stored);
        let grew = run.items.add(given);
        run.note(grew);
        let (stored, inside) = self.resolve_parts(run, context, stored.0.iter());
        run.ops.extend(inside.into_iter().map(|value| Op::Escape(value, INSIDE)));
        for object in objects {
          if later {
            run.ops.push(Op::Escape(object, LATER));
          } else {
            run.ops.push(Op::Weaken(object, stored.clone()));
          }
        }
        if later {
          run.ops.push(Op::Escape(stored, LATER));
        }
      }
      Effect::HandOn(places) => {
        for value in self.resolve_places(run, context, places) {
          run.ops.push(Op::Escape(value, HANDED_ON));
        }
      }
      Effect::Call {
        site,
        callee,
        positional,
        keywords,
        unknown,
      } => {
        let positional_places = positional;
        let unknown_places = unknown;
        let positional: Vec<Ty> = positional
          .iter()
          .map(|places| self.resolve_value(run, context, places))
          .collect();
        let keywords: Vec<(String, Ty)> = keywords
          .iter()
          .map(|(name, places)| (name.clone(), self.resolve_value(run, context, places)))
          .collect();
        let unknown = self.resolve_value(run, context, unknown);
        // Joined once at the end: a call may reach hundreds, and each may give what the others do.
        let mut results: Vec<Ty> = Vec::new();
        let mut gives_items = false;
        for target in self.summary_targets(run, context, callee) {
          let returned = match target {
            Target::Function(id, receiver) => {
              let first = receiver.into_iter().collect();
              self.hand_summary(run, id, later, first, &positional, &keywords, &unknown)
            }
            Target::With(id, first) => {
              self.hand_summary(run, id, later, first, &positional, &keywords, &unknown)
            }
            Target::Construct(init) => {
              if let Some(init) = init {
                let first = vec![Ty::External];
                self.hand_summary(run, init, later, first, &positional, &keywords, &unknown);
              }
              Ty::External
            }
            Target::Collection(collection, changes) => {
              let given = Ty::union(
                positional
                  .iter()
                  .cloned()
                  .chain([unknown.clone(), Ty::Never]),
              );
              if changes {
                let grew = run.items.add(given.clone());
                run.note(grew);
                let handed = positional_places.iter().chain([unknown_places]);
                let handed = handed.flat_map(|places| &places.0);
                let (given, inside) = self.resolve_parts(run, context, handed);
                run.ops.extend(inside.into_iter().map(|value| Op::Escape(value, INSIDE)));
                if later {
                  run.ops.push(Op::Escape(collection.clone(), LATER));
                  run.ops.push(Op::Escape(given, LATER));
                } else {
                  run.ops.push(Op::Weaken(collection.clone(), given));
                }
              }
              // What it gives is one of its items.
              let mut objects = Vec::new();
              self.saw(run, &collection);
              if self.scope.heap.is_declared(&collection) {
                self.relied.on_declared.set(true);
              }
              self.scope.heap.objects_loaded(&collection, &mut objects);
              results.extend(objects.into_iter().map(Ty::Ref));
              gives_items = true;
              continue;
            }
            Target::Hook(hook, object) => {
              run.ops.push(Op::Hook(hook, object));

              Ty::External
            }
            Target::Unseen(receiver) => {
              let handed = positional
                .iter()
                .chain(keywords.iter().map(|(_, value)| value))
                .chain([&unknown])
                .cloned()
                .chain(receiver);
              run.ops.extend(handed.map(|value| Op::Escape(value, UNSEEN)));

              Ty::External
            }
          };
          if !results.contains(&returned) {
            results.push(returned);
          }
        }
        if gives_items {
          results.push(run.read(context, Source::Items).clone());
        }
        let result = Ty::union(results.into_iter().chain([Ty::Never]));
        let grew = run.contexts[context].results.entry(*site).or_default().add(result);
        run.note(grew);
      }
    }
  }

  /// How setting `attr` on each of these objects goes, as a followed write goes: through a
  /// data descriptor of the project's `__set__` (handed what is set, as a call), as code not
  /// followed (the class hooks writes), or as a plain write.
  fn summary_write_hooks(
    &mut self,
    run: &mut Run,
    objects: &[Ty],
    attr: &str,
    value: &Ty,
    later: bool,
  ) -> Vec<Written> {
    let mut written = Vec::new();
    for object in objects {
      self.saw(run, object);
      let setter = object.instance_class().and_then(|class| {
        if super::super::is_dunder(attr)
          || self.classes[class].writes_hooked
          || !self.reads_plainly(class)
        {
          return None;
        }
        let Some(Ty::Ref(
          descriptor @ ObjectRef {
            kind: ObjectKind::Instance(kind),
            ..
          },
        )) = self.class_attribute(class, attr).cloned()
        else {
          return None;
        };
        self.saw_class(run, kind);
        if !self.reads_plainly(kind) || self.classes[kind].writes_hooked {
          return None;
        }
        match self.class_attribute(kind, "__set__") {
          Some(Ty::Function { id, .. }) => Some((*id, descriptor)),
          _ => None,
        }
      });
      written.push(if let Some((set, descriptor)) = setter {
        let first = vec![Ty::Ref(descriptor), object.clone(), value.clone()];
        self.hand_summary(run, set, later, first, &[], &[], &Ty::Never);
        Written::Set
      } else if self.write_is_hooked(object, attr) {
        Written::Hooked
      } else {
        Written::Plain
      });
    }
    written
  }

  /// [`TyCheck::apply_summary_op`], said by the summary of `by`: what it gives up on was given
  /// up on there, when the run explains that.
  fn apply_summary_op_of(&mut self, by: FuncId, op: Op) {
    let module = self.functions[by].module;
    let span = self.def(by).name_span;
    let sites = crate::heap::enter_call_site();
    let site = crate::heap::note_site(module, span);
    self.apply_summary_op(op);
    crate::heap::restore_site(site);
    crate::heap::leave_call_site(sites);
  }

  fn apply_summary_op(&mut self, op: Op) {
    match op {
      Op::MayWrite(object, attr, value) => crate::heap::giving_up_for(MAY_WRITE, || {
        self.summary_may_write(&object, &attr, &value)
      }),
      Op::Weaken(object, stored) => {
        crate::heap::giving_up_for(WEAKEN, || self.summary_weaken(&object, &stored))
      }
      Op::Escape(value, reason) => {
        if !matches!(value, Ty::External | Ty::Never) {
          crate::heap::giving_up_for(reason, || self.escape_for_reason_given(&value));
        }
      }
      Op::Unseen(func, handed) => crate::heap::giving_up_for(NO_SUMMARY, || {
        self.run_unseen(func);
        for value in handed {
          self.note_given_unseen_names(&value);
          self.escape(&value);
        }
      }),
      Op::Hook(hook, object) => {
        for held in self.scope.heap.reachable(&object) {
          self.scope.heap.forget(held);
        }
        self.run_unseen(hook);
      }
      Op::Rebinds(func) => {
        let def = self.def(func);
        for name in &def.rebinds {
          self.rebind_reached(func, name);
        }
        // A closure whose enclosing call has returned rebinds the variables it kept.
        let info = &self.functions[func];
        if !info.home_is_module && !def.rebinds.is_empty() {
          let home = info.home;
          self.scope.forget_closed_by(home, &[], &def.rebinds);
        }
        for (class, attr) in self.functions[func].class_writes.clone() {
          self.class_attr_unknown_here(class, &attr);
          self.note_class_attr_given_up(class, &attr);
        }
      }
    }
  }

  /// What is set may be a function, which the value a may-set leaves does not keep: code may
  /// call it later through the attribute, unseen. A class is left as escaping a collection that
  /// holds one leaves it.
  fn summary_keep_callables(&mut self, value: &Ty) {
    let mut values = Vec::new();
    members(value, &mut values);
    for value in values {
      if matches!(value, Ty::Function { .. } | Ty::BoundMethod { .. }) {
        self.escape(&value);
      }
    }
  }

  /// `object.attr` may now hold `value`, or still what it held.
  fn summary_may_write(&mut self, object: &Ty, attr: &str, value: &Ty) {
    self.summary_keep_callables(value);
    match object {
      Ty::Ref(
        target @ ObjectRef {
          kind: ObjectKind::Instance(_),
          ..
        },
      ) => {
        let Ty::Instance { attrs, .. } = self.scope.heap.contents(*target) else {
          // Nothing is known of what it holds: what is set on it is reached through it,
          // unseen.
          let because = self.scope.heap.why(*target);
          crate::heap::giving_up_after(because, || {
            crate::heap::giving_up_for(WRITTEN_TO_UNKNOWN, || self.forget_held(value))
          });
          return;
        };
        let held = attrs.get(attr).cloned().unwrap_or(Ty::Never);
        let maybe = Ty::union([held, value.clone(), Ty::External]);
        self.write_attribute(object, attr, &maybe, true);
      }
      Ty::Class { id, .. } => {
        let before = self.own_class_attribute(*id, attr);
        let held = before.clone().unwrap_or(Ty::Never);
        let maybe = Ty::union([held, value.clone(), Ty::External]);
        self.scope.note_class_attr_before(*id, attr, before);
        self.scope.set_class_attr(*id, attr, maybe);
      }
      Ty::Module(name) => {
        let Some(module) = self.index.module(name) else {
          return;
        };
        let held = self
          .scope
          .module_variable(module, attr)
          .cloned()
          .unwrap_or(Ty::Never);
        let maybe = Ty::union([held, value.clone(), Ty::External]);
        self.scope.set_module_variable(module, attr, maybe);
      }
      // Held there, unseen, as where a followed statement sets it on what is not known: no code
      // was handed it.
      _ => crate::heap::giving_up_for(WRITTEN_TO_UNKNOWN, || self.forget_held(value)),
    }
  }

  /// What `object` holds may have been changed, and it may now hold `stored`.
  fn summary_weaken(&mut self, object: &Ty, stored: &Ty) {
    // Of a collection it is what it holds that changed, not what those are.
    if object.instance_class().is_some() || matches!(object, Ty::Class { .. }) {
      self.note_given_unseen_names(object);
    }
    self.summary_keep_callables(stored);
    let Ty::Ref(target) = object else {
      // A class or module changed by name, or something not followed.
      if !matches!(object, Ty::Tuple(_)) {
        self.escape(object);
      }
      self.escape(stored);
      return;
    };
    let target = *target;
    for object in self.scope.heap.may_be(target) {
      let weakened = match self.scope.heap.contents(object) {
        Ty::Instance {
          class, name, attrs, ..
        } => {
          // An object's attributes do not hold what is put in its items.
          self.escape(stored);
          Ty::Instance {
            class,
            name,
            attrs: attrs
              .into_inner()
              .into_iter()
              .map(|(attr, value)| (attr, Ty::union([value, Ty::External])))
              .collect(),
            partial: true,
          }
        }
        Ty::List(element, items) => {
          let held = items.into_iter().flat_map(|items| items.into_inner());
          let element = Ty::union(
            [*element, stored.clone(), Ty::External]
              .into_iter()
              .chain(held),
          );
          Ty::List(Box::new(element), None)
        }
        Ty::Set(kind, element, _) => Ty::Set(kind, Box::new(Ty::union([
          *element,
          stored.clone(),
          Ty::External,
        ])), None),
        Ty::Dict {
          key,
          value,
          entries,
          known,
        } => {
          let held = entries
            .into_iter()
            .chain(known)
            .flat_map(|entries| entries.into_inner().into_values())
            .map(|entry| entry.value);
          let value = Ty::union(
            [*value, stored.clone(), Ty::External]
              .into_iter()
              .chain(held),
          );
          Ty::dict(Ty::union([*key, stored.clone(), Ty::External]), value)
        }
        _ => continue,
      };
      self.scope.heap.store(object, weakened);
    }
  }
}

