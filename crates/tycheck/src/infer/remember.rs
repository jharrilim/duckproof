//! Calls followed to their end, remembered: a call made again with the same arguments, from a
//! state the same in everything the first one read, does and gives what that one did, without
//! being followed again. peewee's tests each set up from the same state and call the same
//! methods of the same database; following each of seven possible backends anew for every one
//! of them was most of the time the project took.
//!
//! What may be remembered is narrow: a function of a module or a method (not a closure, which
//! sees its caller's variables), handed no closure, whose call was followed to its end; found
//! nothing to report, changed nothing but objects in the store, and nothing the checker knows of
//! classes or functions; made no class, and did not give up on the whole store. It is taken
//! again only from the same place in the paths of its callers (what is reported inside a call
//! depends on whether it is reached on every path), while every object it read holds what it
//! held, every search of the store by kind finds what it found, the frames of the modules (and
//! of its callers, if it ran a closure), what closures kept and what was written on classes are
//! the very same, the classes it consulted are as they were, no function has been altered or
//! replaced since, and none of the functions it called is running (one that is would be cut
//! short). Objects it made are made again, under names of their own.

use crate::hash::HashMap;

use super::TyCheck;
use crate::heap::{Changes, Mark, Query, Seen};
use crate::scope::{Frame, World};
use crate::ty::{FuncId, ObjId, Ty};

/// How many calls of one function are remembered.
const MAX_REMEMBERED: usize = 8;

/// What a remembered call was made with, and in what context.
#[derive(Clone, PartialEq)]
pub(super) struct CallKey {
  func: FuncId,
  args: Vec<Ty>,
  extra_positional: Vec<Ty>,
  extra_keywords: Vec<(String, Ty)>,
  extra_maybe: Vec<(String, Ty)>,
  depth: u32,
  quiet: bool,
  running_test: bool,
  setting_up: bool,
  current: usize,
  /// How deep in conditions the call is made, whether it is reached on every path of the
  /// outermost call, and whether a name is missing only for now: what is reported inside it
  /// depends on these.
  conditions: u32,
  reached: bool,
  missing_for_now: bool,
  /// What `isinstance` tests found of the objects given for parameters (see
  /// `Usage::entry_class_tests`): the body may answer its own tests by them.
  class_tests: Vec<(String, Vec<(usize, bool)>)>,
}

/// How a class stood, as far as a remembered call depends on it.
type ClassMark = (u32, bool, bool, bool, bool, bool, usize, usize);

/// A call followed to its end, remembered.
pub(super) struct Remembered {
  key: CallKey,
  world: World,
  seen: Seen,
  reads: Vec<ObjId>,
  queries: Vec<Query>,
  classes: Vec<(usize, ClassMark)>,
  class_reassigned: bool,
  assigned_generation: u64,
  function_epoch: u64,
  /// Every function a call was made of while it ran, and the functions it consulted.
  reached: Vec<crate::FuncId>,
  /// Whether one of them is a closure, which may read and write its callers' variables.
  reaches_closure: bool,
  consulted_functions: Vec<usize>,
  fuel_used: u64,
  work_used: u64,
  changes: Changes,
  result: (Ty, Frame),
  /// The classes and factories of the dicts it made (see `TyCheck::dict_kinds`), by their
  /// names then.
  dict_kinds: Vec<(ObjId, super::DictKind)>,
  yielded: Option<Ty>,
  last_call_returned: bool,
  relied_on_declared: bool,
  relied_on_unseen: Option<&'static str>,
}

/// How often remembering paid, for `DUCKPROOF_REMEMBER_STATS`.
#[derive(Default)]
pub(super) struct RememberStats {
  pub taken: u64,
  pub kept: u64,
  pub not_kept: u64,
  /// Calls looked for and not taken again, by the first thing that differed: no call of the
  /// function kept, the arguments, the rest of the state, a class consulted, an object read.
  pub missed: [u64; 5],
}

impl TyCheck<'_> {
  /// [`TyCheck::eval_body`], taken from a remembered call where one holds, and remembered
  /// where it may be.
  pub(super) fn eval_body_remembered(
    &mut self,
    func: FuncId,
    args: Vec<Ty>,
    extra_positional: Vec<Ty>,
    extra_keywords: Vec<(String, Ty)>,
    extra_maybe: Vec<(String, Ty)>,
  ) -> Option<(Ty, Frame)> {
    let class_tests = std::mem::take(&mut self.usage.entry_class_tests);
    if self.usage.varargs_unknown_length
      || !self.may_remember(func, &args, &extra_positional, &extra_keywords, &extra_maybe)
    {
      self.usage.entry_class_tests = class_tests;
      return self.eval_body(func, args, extra_positional, extra_keywords, extra_maybe);
    }
    let key = CallKey {
      func,
      args,
      extra_positional,
      extra_keywords,
      extra_maybe,
      depth: self.following.depth,
      quiet: self.quiet > 0,
      running_test: self.running_test,
      setting_up: self.setting_up,
      current: self.current,
      conditions: self.depth(),
      reached: self.reached_on_every_path(),
      missing_for_now: self.relied.missing_for_now,
      class_tests,
    };
    if let Some(result) = self.take_remembered(&key) {
      self.remembering.stats.taken += 1;
      return Some(result);
    }

    // Followed, and what it reads and does recorded.
    let world = self.scope.world();
    let before = self.scope.heap.clone();
    let mark = Mark::now();
    let fuel = self.budget.fuel;
    let work = self.budget.work;
    let epoch = self.remembering.world_epoch;
    let findings = self.findings_count();
    let consulted_from = self.consulted.borrow().len();
    let consulted_functions_from = self.consulted_functions.borrow().len();
    let classes = self.classes.len();
    let functions = self.functions.len();
    let function_epoch = self.remembering.function_epoch;
    let reached_from = self.remembering.reached_log.len();
    let forgettings = crate::heap::forgettings();
    self.remembering.recordings += 1;
    let outer_declared = self.relied.on_declared.replace(false);
    let outer_unseen = self.relied.on_unseen.replace(None);
    let class_reassigned = self.assigned.class_reassigned;
    let assigned_generation = self.assigned.generation;
    let recording = crate::heap::start_recording();
    self.usage.entry_class_tests = key.class_tests.clone();
    let result = self.eval_body(
      key.func,
      key.args.clone(),
      key.extra_positional.clone(),
      key.extra_keywords.clone(),
      key.extra_maybe.clone(),
    );
    let (reads, queries) = crate::heap::finish_recording(recording);
    self.remembering.recordings -= 1;
    let mut reached = self.remembering.reached_log[reached_from..].to_vec();
    if self.remembering.recordings == 0 {
      self.remembering.reached_log.clear();
    }
    reached.sort_unstable();
    reached.dedup();
    let relied_on_declared = self.relied.on_declared.get();
    let relied_on_unseen = self.relied.on_unseen.get();
    self.relied.on_declared.set(outer_declared || relied_on_declared);
    self.relied.on_unseen.set(outer_unseen.or(relied_on_unseen));

    let result = result?;
    let unchanged_outside = self.last_call.cut.is_none()
      && !self.budget.exhausted
      && self.raising.caught.is_none()
      && self.findings_count() == findings
      && self.remembering.world_epoch == epoch
      && self.assigned.class_reassigned == class_reassigned
      && self.assigned.generation == assigned_generation
      && self.remembering.function_epoch == function_epoch
      && self.classes.len() == classes
      && self.functions.len() == functions
      && crate::heap::forgettings() == forgettings
      && self.none_running(&reached)
      && self.scope.is_world(&world, self.any_closure(&reached))
      && fuel >= self.budget.fuel;
    if !unchanged_outside {
      self.remembering.stats.not_kept += 1;
      return Some(result);
    }
    let mut consulted: Vec<usize> = self.consulted.borrow()[consulted_from..].to_vec();
    consulted.sort_unstable();
    consulted.dedup();
    let mut consulted_functions: Vec<usize> =
      self.consulted_functions.borrow()[consulted_functions_from..].to_vec();
    consulted_functions.sort_unstable();
    consulted_functions.dedup();
    let remembered = Remembered {
      key,
      world,
      seen: before.seen(&reads, &queries, mark),
      reads,
      queries,
      classes: consulted
        .into_iter()
        .map(|class| (class, self.remembered_class_mark(class)))
        .collect(),
      class_reassigned,
      assigned_generation,
      function_epoch,
      reaches_closure: self.any_closure(&reached),
      reached,
      consulted_functions,
      fuel_used: fuel - self.budget.fuel,
      work_used: self.budget.work - work,
      changes: self.scope.heap.changes_since(&before, mark),
      dict_kinds: self
        .dict_kinds
        .iter()
        .filter(|(id, _)| mark.made_since(**id))
        .map(|(id, kind)| (*id, kind.clone()))
        .collect(),
      result: result.clone(),
      yielded: self.last_call.yielded.clone(),
      last_call_returned: self.last_call.returned,
      relied_on_declared,
      relied_on_unseen,
    };
    let kept = self.remembering.calls.entry(remembered.key.func).or_default();
    if kept.len() == MAX_REMEMBERED {
      kept.remove(0);
    }
    kept.push(remembered);
    self.remembering.stats.kept += 1;
    Some(result)
  }

  /// Whether a call of `func` with these may be remembered: a function of a module or a
  /// method, not a closure, which sees its caller's variables, and handed no closure; outside
  /// anything that keeps track of the call's own paths (a `try` being recorded, a loop, a
  /// handler waiting, a class being made, a `__getattr__` whose `raise` statements are
  /// counted). Only while running tests: elsewhere a call is rarely made twice from the same
  /// state.
  fn may_remember(
    &self,
    func: FuncId,
    args: &[Ty],
    extra_positional: &[Ty],
    extra_keywords: &[(String, Ty)],
    extra_maybe: &[(String, Ty)],
  ) -> bool {
    if !self.running_test
      || !self.functions[func].home_is_module
      || crate::heap::is_holding()
      || !self.raising.catching.is_empty()
      || !self.loops.runs.is_empty()
      || !self.making_class.is_empty()
      || self.speculative > 0
      || self.raising.raised.is_some()
      || self.budget.exhausted
    {
      return false;
    }
    let closure = |ty: &Ty| {
      self
        .scope
        .heap
        .functions(ty)
        .iter()
        .any(|id| !self.functions[*id].home_is_module)
    };
    !args
      .iter()
      .chain(extra_positional)
      .chain(extra_keywords.iter().chain(extra_maybe).map(|(_, ty)| ty))
      .any(closure)
  }

  /// A remembered call made with `key` that still holds, done again: what it wrote is
  /// written, what it made is made anew, and what it gave is given.
  fn take_remembered(&mut self, key: &CallKey) -> Option<(Ty, Frame)> {
    if std::env::var_os("DUCKPROOF_REMEMBER_STATS").is_some() {
      let reason = match self.remembering.calls.get(&key.func) {
        None => 0,
        Some(kept) if !kept.iter().any(|r| r.key == *key) => 1,
        Some(kept)
          if !kept
            .iter()
            .any(|r| r.key == *key && self.scope.is_world(&r.world, r.reaches_closure)) =>
        {
          2
        }
        Some(kept)
          if !kept.iter().any(|r| {
            r.key == *key
              && self.scope.is_world(&r.world, r.reaches_closure)
              && r.classes.iter().all(|(c, m)| self.remembered_class_mark(*c) == *m)
          }) =>
        {
          3
        }
        Some(_) => 4,
      };
      self.remembering.stats.missed[reason] += 1;
    }
    let kept = self.remembering.calls.get(&key.func)?;
    let at = kept.iter().rposition(|remembered| {
      remembered.key == *key
        && self.budget.fuel >= remembered.fuel_used
        && remembered.class_reassigned == self.assigned.class_reassigned
        && remembered.assigned_generation == self.assigned.generation
        && remembered.function_epoch == self.remembering.function_epoch
        && self.none_running(&remembered.reached)
        && self.scope.is_world(&remembered.world, remembered.reaches_closure)
        && remembered
          .classes
          .iter()
          .all(|(class, mark)| self.remembered_class_mark(*class) == *mark)
        && self.scope.heap.still_sees(&remembered.seen)
    })?;
    let remembered = &self.remembering.calls[&key.func][at];
    let renamed = self.scope.heap.replay(&remembered.changes);
    let rename = |id: ObjId| renamed.get(&id).copied().unwrap_or(id);
    let (mut returned, mut frame) = remembered.result.clone();
    let mut yielded = remembered.yielded.clone();
    if !renamed.is_empty() {
      returned.rename_objects(&rename);
      for value in frame.vars.values_mut() {
        value.rename_objects(&rename);
      }
      if let Some(yielded) = &mut yielded {
        yielded.rename_objects(&rename);
      }
    }
    // The dicts it made, made again, keep their classes and factories, which may be of what
    // it made too.
    for (id, kind) in &remembered.dict_kinds {
      let mut kind = kind.clone();
      if !renamed.is_empty() {
        kind.rename_objects(&rename);
      }
      self.dict_kinds.insert(rename(*id), kind);
    }
    if self.remembering.recordings > 0 {
      self.remembering.reached_log.extend(&remembered.reached);
    }
    crate::heap::note_reads(&remembered.reads, &remembered.queries);
    self.budget.fuel -= remembered.fuel_used;
    self.budget.work += remembered.work_used;
    self.last_call.yielded = yielded;
    self.last_call.returned = remembered.last_call_returned;
    if remembered.relied_on_declared {
      self.relied.on_declared.set(true);
    }
    if let Some(note) = remembered.relied_on_unseen {
      self.relied.on_unseen.set(Some(note));
    }
    let classes: Vec<usize> = remembered.classes.iter().map(|(class, _)| *class).collect();
    self.consulted.borrow_mut().extend(classes);
    let functions = remembered.consulted_functions.clone();
    self.consulted_functions.borrow_mut().extend(functions);
    self.last_call.cut = None;
    Some((returned, frame))
  }

  /// Whether any of `functions` is a closure.
  fn any_closure(&self, functions: &[crate::FuncId]) -> bool {
    functions.iter().any(|id| !self.functions[*id].home_is_module)
  }

  /// Whether none of `functions` is running: a call of one that is may be cut short, which a
  /// call remembered while none was would not be.
  fn none_running(&self, functions: &[crate::FuncId]) -> bool {
    functions.iter().all(|id| self.functions[*id].active == 0)
  }

  /// How class `class` stands, as a remembered call depends on it.
  fn remembered_class_mark(&self, class: usize) -> ClassMark {
    let info = &self.classes[class];
    (
      info.patches,
      info.replaced,
      info.handed_on,
      info.changed_in_project,
      info.opaque,
      info.set_by_name,
      info.volatile.len(),
      info.attrs.len(),
    )
  }

  /// How many findings there are so far, reported or kept for a call: a call that adds one is
  /// not remembered.
  fn findings_count(&self) -> usize {
    self
      .diagnostics
      .iter()
      .map(|bundle| bundle.items.len())
      .sum::<usize>()
      + self.following.failures.len()
      + self.following.may_fail.len()
  }
}

/// The calls remembered, by function.
pub(super) type RememberedCalls = HashMap<FuncId, Vec<Remembered>>;
