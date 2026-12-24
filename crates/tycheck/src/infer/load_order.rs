//! Imports that fail because the module they read from is still running: a circular import.
//!
//! When module `a` imports `b` and `b` imports from `a`, `b` runs while `a` is part way
//! through, and finds in it only what `a` has bound so far. `from a import name` then raises
//! `ImportError`, and `a.name` raises `AttributeError`, if `a` binds `name` only further on.
//!
//! Which module of a cycle runs first decides where, and whether, it fails. So the order is
//! replayed from each of them in turn, from what each module certainly does as it runs (see
//! [`hir::LoadStep`]). Where the cycle fails whichever of its modules is imported first, it
//! cannot be imported at all: an error. Where it fails only when one of them is imported
//! first, it is a warning when a file nothing in the project imports (a script, a test, a
//! module imported from outside) runs it first; imported first in some other way, one module
//! of a library may be meant never to be.

use crate::hash::{HashMap, HashSet};

use diagnostics::{Diagnostic, Rule, TextRange};
use hir::LoadStep;

use super::TyCheck;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
  NotStarted,
  Running,
  Done,
}

/// A read from a module that is still running, of a name it has not bound yet.
#[derive(Clone)]
struct Failure {
  /// The module the read is in, and where.
  module: usize,
  range: TextRange,
  /// The module read from, and the import in it that is running at the time.
  target: usize,
  waiting: Option<TextRange>,
  name: String,
  /// `from target import name`, rather than `target.name`.
  from_import: bool,
}

/// What running a module's body does to the order modules run in and to what they have bound, with
/// the modules it names looked up. Worked out once for each module: it is replayed for each module
/// of each cycle and each file nothing imports.
#[derive(Default)]
struct Plan<'c> {
  steps: Vec<Step<'c>>,
  /// How many of `steps` come before the body first binds each name.
  bound_after: HashMap<&'c str, usize>,
  /// It may have any name: it does not parse, and is not run.
  unread: bool,
}

enum Step<'c> {
  /// An import begins, here.
  At(Option<TextRange>),
  /// `import name`: each package on the way that is a file of the project, then the module.
  Import(Vec<OnTheWay>),
  /// `from ... import *`.
  Anything,
  /// Module `target` is given a name (`other.attr = ...`).
  Give { target: usize, name: &'c str },
  /// `name` is read from module `target`.
  Read {
    target: usize,
    name: &'c str,
    range: TextRange,
    from_import: bool,
  },
}

struct OnTheWay {
  module: usize,
  /// The package it is in, which gets it as an attribute of this name once it has run.
  parent: Option<(usize, String)>,
}

impl TyCheck<'_> {
  fn load_plan(&self, id: usize) -> Plan<'_> {
    let index = self.index;
    let module = &self.modules[id];
    let mut plan = Plan::default();
    if module.has_syntax_errors {
      plan.unread = true;
      return plan;
    }
    // The names that hold a module of the project, and which.
    let mut aliases: HashMap<&str, String> = HashMap::default();
    for step in &module.load_steps {
      match step {
        LoadStep::Import {
          module: name,
          asname,
          range,
        } => {
          plan.steps.push(Step::At(Some(*range)));
          plan.steps.push(Step::Import(self.on_the_way(name)));
          let (bound, held) = match asname {
            Some(asname) => (asname.as_str(), name.as_str()),
            None => {
              let top = name.split('.').next().unwrap_or(name);
              (top, top)
            }
          };
          plan.binds(bound);
          match index.contains(held) {
            true => aliases.insert(bound, held.to_string()),
            false => aliases.remove(bound),
          };
        }
        LoadStep::ImportFrom {
          level,
          module: from,
          names,
        } => {
          let source = index.resolve(id, *level, from.as_deref());
          let source = source.filter(|source| index.contains(source));
          if let Some(source) = &source {
            plan.steps.push(Step::At(names.first().map(|(_, _, range)| *range)));
            plan.steps.push(Step::Import(self.on_the_way(source)));
          }
          for (name, asname, range) in names {
            if name == "*" {
              plan.steps.push(Step::Anything);
              continue;
            }
            let bound = asname.as_ref().unwrap_or(name).as_str();
            aliases.remove(bound);
            if let Some(source) = &source {
              let submodule = format!("{source}.{name}");
              if index.contains(&submodule) {
                // A submodule is imported, whether or not the package has finished.
                plan.steps.push(Step::Import(self.on_the_way(&submodule)));
                aliases.insert(bound, submodule);
              } else if let Some(target) = index.module(source)
                // One that is not a Python file of the project is there.
                && !index.is_submodule(source, name)
              {
                plan.steps.push(Step::Read {
                  target,
                  name,
                  range: *range,
                  from_import: true,
                });
              }
            }
            plan.binds(bound);
          }
        }
        LoadStep::Binds(names) => {
          for name in names {
            plan.binds(name);
            aliases.remove(name.as_str());
          }
        }
        // `other.attr = ...` gives a module of the project the name.
        LoadStep::Store { base, attr } => {
          let held = aliases.get(base.as_str());
          if let Some(target) = held.and_then(|held| index.module(held)) {
            plan.steps.push(Step::Give { target, name: attr });
          }
        }
        LoadStep::Read { base, attr, range } => {
          if let Some(held) = aliases.get(base.as_str())
            && let Some(target) = index.module(held)
            // Whether a submodule is an attribute yet is not followed.
            && !index.contains(&format!("{held}.{attr}"))
          {
            plan.steps.push(Step::Read {
              target,
              name: attr,
              range: *range,
              from_import: false,
            });
          }
        }
      }
    }
    plan
  }

  /// The modules `import name` runs, if they have not.
  fn on_the_way(&self, name: &str) -> Vec<OnTheWay> {
    let mut modules = Vec::new();
    let mut parent: Option<usize> = None;
    let mut end = 0;
    for part in name.split('.') {
      end += part.len();
      let found = self.index.module(&name[..end]);
      if let Some(module) = found {
        modules.push(OnTheWay {
          module,
          parent: parent.map(|parent| (parent, part.to_string())),
        });
      }
      parent = found;
      end += 1;
    }
    modules
  }
}

impl<'c> Plan<'c> {
  fn binds(&mut self, name: &'c str) {
    self.bound_after.entry(name).or_insert(self.steps.len());
  }
}

/// One replay of the order in which the modules run.
struct Replay<'p, 'm> {
  check: &'p TyCheck<'m>,
  plans: &'p [Plan<'p>],
  status: Vec<Status>,
  /// How many steps of its plan each module has taken.
  taken: Vec<usize>,
  /// The names each module was given by others so far.
  given: Vec<HashSet<&'p str>>,
  /// The module may have any name, from a star import or in ways not written as bindings.
  anything: Vec<bool>,
  /// For a running module, the import it is running.
  at: Vec<Option<TextRange>>,
}

impl<'p, 'm> Replay<'p, 'm> {
  fn new(check: &'p TyCheck<'m>, plans: &'p [Plan<'p>]) -> Self {
    let count = plans.len();
    Replay {
      check,
      plans,
      status: vec![Status::NotStarted; count],
      taken: vec![0; count],
      given: vec![HashSet::default(); count],
      anything: vec![false; count],
      at: vec![None; count],
    }
  }

  /// Whether module `id` may have bound `name` by now.
  fn has(&self, id: usize, name: &str) -> bool {
    let module = &self.check.modules[id];
    self.plans[id].bound_after.get(name).is_some_and(|after| *after <= self.taken[id])
      || self.given[id].contains(name)
      || self.anything[id]
      || module.names.binds_unseen
      // `global name` in a function it may have called.
      || module.rebound_by_functions.iter().any(|bound| bound == name)
      || module.names.module_names.iter().any(|bound| bound == "__getattr__")
      || name.starts_with("__") && name.ends_with("__")
  }

  /// Runs `import name`: each package on the way, then the module.
  fn import(&mut self, on_the_way: &'p [OnTheWay]) -> Result<(), Failure> {
    for next in on_the_way {
      if self.status[next.module] == Status::NotStarted {
        self.run(next.module)?;
        // A submodule becomes an attribute of its package once it has run.
        if let Some((parent, name)) = &next.parent {
          self.given[*parent].insert(name);
        }
      }
    }
    Ok(())
  }

  /// Runs module `id`'s body.
  fn run(&mut self, id: usize) -> Result<(), Failure> {
    let plan = &self.plans[id];
    if plan.unread {
      self.status[id] = Status::Done;
      self.anything[id] = true;
      return Ok(());
    }
    self.status[id] = Status::Running;
    for (taken, step) in plan.steps.iter().enumerate() {
      self.taken[id] = taken;
      match step {
        Step::At(range) => self.at[id] = *range,
        Step::Import(on_the_way) => self.import(on_the_way)?,
        Step::Anything => self.anything[id] = true,
        Step::Give { target, name } => {
          self.given[*target].insert(name);
        }
        Step::Read {
          target,
          name,
          range,
          from_import,
        } => {
          if self.status[*target] == Status::Running && !self.has(*target, name) {
            return Err(Failure {
              module: id,
              range: *range,
              target: *target,
              waiting: self.at[*target],
              name: name.to_string(),
              from_import: *from_import,
            });
          }
        }
      }
    }
    self.status[id] = Status::Done;
    self.at[id] = None;
    Ok(())
  }
}

impl TyCheck<'_> {
  /// The modules each module certainly imports as it runs, packages on the way included.
  fn import_edges(&self) -> Vec<Vec<usize>> {
    let index = self.index;
    let mut edges = vec![Vec::new(); self.modules.len()];
    for (id, module) in self.modules.iter().enumerate() {
      if module.has_syntax_errors {
        continue;
      }
      let add = |name: &str, edges: &mut Vec<Vec<usize>>| {
        let mut prefix = String::new();
        for part in name.split('.') {
          if !prefix.is_empty() {
            prefix.push('.');
          }
          prefix.push_str(part);
          if let Some(target) = index.module(&prefix)
            && !edges[id].contains(&target)
          {
            edges[id].push(target);
          }
        }
      };
      for step in &module.load_steps {
        match step {
          LoadStep::Import { module: name, .. } => add(name, &mut edges),
          LoadStep::ImportFrom {
            level,
            module: from,
            names,
          } => {
            let Some(source) = index.resolve(id, *level, from.as_deref()) else {
              continue;
            };
            add(&source, &mut edges);
            for (name, _, _) in names {
              let submodule = format!("{source}.{name}");
              if index.contains(&submodule) {
                add(&submodule, &mut edges);
              }
            }
          }
          _ => {}
        }
      }
    }
    edges
  }

  /// The modules of the project that module `id` imports anywhere in its body: in functions,
  /// `try` and `if` too.
  fn imported_anywhere(&self, id: usize) -> Vec<usize> {
    let index = self.index;
    let mut found = Vec::new();
    for import in &self.modules[id].imports {
      let Some(source) = index.resolve(id, import.level, import.module.as_deref()) else {
        continue;
      };
      found.extend(index.module(&source));
      for name in &import.names {
        found.extend(index.module(&format!("{source}.{name}")));
      }
    }
    found
  }

  /// Reports, in every file, the imports and attribute reads that fail because the module
  /// read from is still running.
  pub(super) fn check_load_order(&mut self) {
    let edges = self.import_edges();
    // The failure, and, unless it fails whichever module of its cycle runs first, the file
    // whose running it fails in.
    let mut found: Vec<(Failure, Option<usize>)> = Vec::new();
    let mut add = |failure: Failure, first: Option<usize>| {
      let seen = found
        .iter()
        .any(|(known, _)| known.module == failure.module && known.range == failure.range);
      if !seen {
        found.push((failure, first));
      }
    };
    let cycles = cycles(&edges);
    if cycles.is_empty() {
      return;
    }
    let plans: Vec<Plan> = (0..self.modules.len()).map(|id| self.load_plan(id)).collect();
    let on_the_way: Vec<Vec<OnTheWay>> = (0..self.modules.len())
      .map(|id| self.on_the_way(self.index.name(id)))
      .collect();
    for cycle in &cycles {
      // Where importing each of its modules first fails, if it does.
      // A failure in another cycle, reached on the way, says nothing of this one.
      let failures: Vec<Option<Failure>> = cycle
        .iter()
        .map(|first| {
          Replay::new(self, &plans)
            .import(&on_the_way[*first])
            .err()
            .filter(|failure| cycle.contains(&failure.module) && cycle.contains(&failure.target))
        })
        .collect();
      if failures.iter().all(Option::is_some) {
        for failure in failures.into_iter().flatten() {
          add(failure, None);
        }
      }
    }
    // A file nothing else imports is where the program starts, or is imported from outside:
    // run first, it decides which module of a cycle runs first.
    let in_cycle: HashSet<usize> = cycles.iter().flatten().copied().collect();
    let imported = self.imported_modules();
    for entry in (0..self.modules.len()).filter(|id| !imported[*id]) {
      if !reaches(&edges, entry, &in_cycle) {
        continue;
      }
      let mut replay = Replay::new(self, &plans);
      if let Err(failure) = replay.import(&on_the_way[entry]) {
        // A module that ran may have imported one of the circle first, in a way not
        // followed (in a `try`, in a function it called): then it is not known which ran
        // first.
        let circle = cycles.iter().find(|cycle| cycle.contains(&failure.module));
        let maybe_first = circle.is_some_and(|circle| {
          (0..self.modules.len())
            .filter(|module| replay.status[*module] != Status::NotStarted)
            .any(|module| {
              self
                .imported_anywhere(module)
                .iter()
                .any(|target| circle.contains(target) && !edges[module].contains(target))
            })
        });
        if !maybe_first {
          add(failure, Some(entry));
        }
      }
    }
    for (failure, first) in found {
      let target = self.index.name(failure.target).to_string();
      let name = &failure.name;
      let what = if failure.from_import {
        format!("`{name}` cannot be imported from `{target}`")
      } else {
        format!("`{target}` has no attribute `{name}` yet")
      };
      let binds_it = self.modules[failure.target]
        .names
        .module_names
        .iter()
        .any(|bound| bound == name);
      let message = if binds_it {
        format!("{what}: `{target}` is still running, and binds `{name}` only further on")
      } else {
        format!("{what}: `{target}` is still running, and has not been given `{name}`")
      };
      let mut diagnostic = match first {
        None => Diagnostic::new(Rule::Circular, message, failure.range).with_note(
          "the modules import each other, and this fails whichever of them is imported first",
        ),
        Some(entry) => {
          Diagnostic::new(Rule::MaybeCircular, message, failure.range).with_note(format!(
            "this fails when `{}` is run or imported first, which nothing in the project \
             imports; imported first, another module of the circle may not fail",
            self.index.name(entry)
          ))
        }
      };
      if let Some(waiting) = failure.waiting {
        let file =
          (failure.target != failure.module).then(|| self.index.paths[failure.target].clone());
        diagnostic =
          diagnostic.with_label_in(file, waiting, format!("`{target}` is running this import"));
      }
      self.diagnostics[failure.module].push(diagnostic);
    }
  }
}

/// Whether module `from` imports, directly or not, a module in `targets`.
fn reaches(edges: &[Vec<usize>], from: usize, targets: &HashSet<usize>) -> bool {
  let mut seen = vec![false; edges.len()];
  let mut pending = vec![from];
  while let Some(node) = pending.pop() {
    if targets.contains(&node) {
      return true;
    }
    if !std::mem::replace(&mut seen[node], true) {
      pending.extend(&edges[node]);
    }
  }
  false
}

/// The groups of two or more modules that import one another, directly or not: the strongly
/// connected components of `edges` (Tarjan's algorithm).
fn cycles(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
  struct Tarjan<'e> {
    edges: &'e [Vec<usize>],
    index: Vec<Option<usize>>,
    low: Vec<usize>,
    on_stack: Vec<bool>,
    stack: Vec<usize>,
    next: usize,
    found: Vec<Vec<usize>>,
  }
  impl Tarjan<'_> {
    fn visit(&mut self, node: usize) {
      self.index[node] = Some(self.next);
      self.low[node] = self.next;
      self.next += 1;
      self.stack.push(node);
      self.on_stack[node] = true;
      for &next in &self.edges[node] {
        match self.index[next] {
          None => {
            self.visit(next);
            self.low[node] = self.low[node].min(self.low[next]);
          }
          Some(index) if self.on_stack[next] => self.low[node] = self.low[node].min(index),
          Some(_) => {}
        }
      }
      if Some(self.low[node]) == self.index[node] {
        let mut component = Vec::new();
        while let Some(member) = self.stack.pop() {
          self.on_stack[member] = false;
          component.push(member);
          if member == node {
            break;
          }
        }
        if component.len() > 1 {
          component.sort_unstable();
          self.found.push(component);
        }
      }
    }
  }
  let count = edges.len();
  let mut tarjan = Tarjan {
    edges,
    index: vec![None; count],
    low: vec![0; count],
    on_stack: vec![false; count],
    stack: Vec::new(),
    next: 0,
    found: Vec::new(),
  };
  for node in 0..count {
    if tarjan.index[node].is_none() {
      tarjan.visit(node);
    }
  }
  tarjan.found
}
