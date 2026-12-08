//! Calls followed to their end, remembered: a call made again with the same arguments, from a
//! state the same in everything the first one read, does and gives what that one did, without
//! being followed again. peewee's tests each set up from the same state and call the same
//! methods of the same database; following each of seven possible backends anew for every one
//! of them was most of the time the project took.
//!
//! What may be remembered is narrow: a function of a module or a method (not a closure, which
//! sees its caller's variables), handed no closure, whose call was followed to its end; found
//! nothing to report, changed nothing but objects in the store, and nothing the checker knows of
//! classes or functions. It is taken again only while every object it read holds what it held,
//! every search of the store by kind finds what it found, the frames of the modules, what
//! closures kept and what was written on classes are the very same, and the classes it consulted
//! are as they were. Objects it made are made again, under names of their own.

use std::collections::HashMap;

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
  fuel_used: u64,
  work_used: u64,
  changes: Changes,
  result: (Ty, Frame),
  /// The factories of the `defaultdict`s it made, by their names then.
  dict_defaults: Vec<(ObjId, Ty)>,
  yielded: Option<Ty>,
  last_call_returned: bool,
  relied_on_declared: bool,
  relied_on_set_by_name: bool,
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
    if !self.may_remember(func, &args, &extra_positional, &extra_keywords, &extra_maybe) {
      return self.eval_body(func, args, extra_positional, extra_keywords, extra_maybe);
    }
    let key = CallKey {
      func,
      args,
      extra_positional,
      extra_keywords,
      extra_maybe,
      depth: self.call_depth,
      quiet: self.quiet > 0,
      running_test: self.running_test,
      setting_up: self.setting_up,
      current: self.current,
    };
    if let Some(result) = self.take_remembered(&key) {
      self.remember_stats.taken += 1;
      return Some(result);
    }

    // Followed, and what it reads and does recorded.
    let world = self.scope.world();
    let before = self.scope.heap.clone();
    let mark = Mark::now();
    let fuel = self.fuel;
    let work = self.work;
    let epoch = self.world_epoch;
    let findings = self.findings_count();
    let consulted_from = self.consulted.borrow().len();
    let outer_declared = self.relied_on_declared.replace(false);
    let outer_by_name = self.relied_on_set_by_name.replace(false);
    let class_reassigned = self.class_reassigned;
    let assigned_generation = self.assigned_generation;
    let recording = crate::heap::start_recording();
    let result = self.eval_body(
      key.func,
      key.args.clone(),
      key.extra_positional.clone(),
      key.extra_keywords.clone(),
      key.extra_maybe.clone(),
    );
    let (reads, queries) = crate::heap::finish_recording(recording);
    let relied_on_declared = self.relied_on_declared.get();
    let relied_on_set_by_name = self.relied_on_set_by_name.get();
    self.relied_on_declared.set(outer_declared || relied_on_declared);
    self
      .relied_on_set_by_name
      .set(outer_by_name || relied_on_set_by_name);

    let Some(result) = result else {
      return None;
    };
    let unchanged_outside = self.cut.is_none()
      && !self.exhausted
      && self.caught.is_none()
      && self.findings_count() == findings
      && self.world_epoch == epoch
      && self.class_reassigned == class_reassigned
      && self.assigned_generation == assigned_generation
      && self.scope.is_world(&world)
      && fuel >= self.fuel;
    if !unchanged_outside {
      self.remember_stats.not_kept += 1;
      return Some(result);
    }
    let mut consulted: Vec<usize> = self.consulted.borrow()[consulted_from..].to_vec();
    consulted.sort_unstable();
    consulted.dedup();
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
      fuel_used: fuel - self.fuel,
      work_used: self.work - work,
      changes: self.scope.heap.changes_since(&before, mark),
      dict_defaults: self
        .dict_defaults
        .iter()
        .filter(|(id, _)| mark.made_since(**id))
        .map(|(id, factory)| (*id, factory.clone()))
        .collect(),
      result: result.clone(),
      yielded: self.yielded.clone(),
      last_call_returned: self.last_call_returned,
      relied_on_declared,
      relied_on_set_by_name,
    };
    let kept = self.remembered.entry(remembered.key.func).or_default();
    if kept.len() == MAX_REMEMBERED {
      kept.remove(0);
    }
    kept.push(remembered);
    self.remember_stats.kept += 1;
    Some(result)
  }

  /// Whether a call of `func` with these may be remembered: a function of a module or a
  /// method, not a closure, which sees its caller's variables, and handed no closure; outside
  /// anything that keeps track of the call's own paths (a `try` being recorded, a loop, a
  /// handler waiting, a class being made). Only while running tests: elsewhere a call is
  /// rarely made twice from the same state.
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
      || self.try_statement_mark.is_some()
      || !self.catching.is_empty()
      || !self.loop_runs.is_empty()
      || !self.making_class.is_empty()
      || self.speculative > 0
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
      let reason = match self.remembered.get(&key.func) {
        None => 0,
        Some(kept) if !kept.iter().any(|r| r.key == *key) => 1,
        Some(kept) if !kept.iter().any(|r| r.key == *key && self.scope.is_world(&r.world)) => 2,
        Some(kept)
          if !kept.iter().any(|r| {
            r.key == *key
              && self.scope.is_world(&r.world)
              && r.classes.iter().all(|(c, m)| self.remembered_class_mark(*c) == *m)
          }) =>
        {
          3
        }
        Some(_) => 4,
      };
      self.remember_stats.missed[reason] += 1;
    }
    let kept = self.remembered.get(&key.func)?;
    let at = kept.iter().rposition(|remembered| {
      remembered.key == *key
        && self.fuel >= remembered.fuel_used
        && remembered.class_reassigned == self.class_reassigned
        && remembered.assigned_generation == self.assigned_generation
        && self.scope.is_world(&remembered.world)
        && remembered
          .classes
          .iter()
          .all(|(class, mark)| self.remembered_class_mark(*class) == *mark)
        && self.scope.heap.still_sees(&remembered.seen)
    })?;
    let remembered = &self.remembered[&key.func][at];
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
    // The `defaultdict`s it made, made again, keep their factories.
    for (id, factory) in &remembered.dict_defaults {
      self.dict_defaults.insert(rename(*id), factory.clone());
    }
    crate::heap::note_reads(&remembered.reads, &remembered.queries);
    self.fuel -= remembered.fuel_used;
    self.work += remembered.work_used;
    self.yielded = yielded;
    self.last_call_returned = remembered.last_call_returned;
    if remembered.relied_on_declared {
      self.relied_on_declared.set(true);
    }
    if remembered.relied_on_set_by_name {
      self.relied_on_set_by_name.set(true);
    }
    let classes: Vec<usize> = remembered.classes.iter().map(|(class, _)| *class).collect();
    self.consulted.borrow_mut().extend(classes);
    self.cut = None;
    Some((returned, frame))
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
      + self.call_failures.len()
      + self.call_may_fail.len()
  }
}

/// The calls remembered, by function.
pub(super) type RememberedCalls = HashMap<FuncId, Vec<Remembered>>;
