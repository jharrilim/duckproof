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

use diagnostics::{Diagnostic, TextRange};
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

/// One replay of the order in which the modules run.
struct Replay<'c, 'm> {
  check: &'c TyCheck<'m>,
  status: Vec<Status>,
  /// The names each module has bound so far.
  bound: Vec<HashSet<String>>,
  /// The module may have any name, from a star import or in ways not written as bindings.
  anything: Vec<bool>,
  /// For a running module, the import it is running.
  at: Vec<Option<TextRange>>,
  /// For each module, the names that hold a module of the project, and which.
  aliases: Vec<HashMap<String, String>>,
}

impl<'c, 'm> Replay<'c, 'm> {
  fn new(check: &'c TyCheck<'m>) -> Self {
    let count = check.modules.len();
    Replay {
      check,
      status: vec![Status::NotStarted; count],
      bound: vec![HashSet::default(); count],
      anything: vec![false; count],
      at: vec![None; count],
      aliases: vec![HashMap::default(); count],
    }
  }

  /// Whether module `id` may have bound `name` by now.
  fn has(&self, id: usize, name: &str) -> bool {
    let module = &self.check.modules[id];
    self.bound[id].contains(name)
      || self.anything[id]
      || module.names.binds_unseen
      // `global name` in a function it may have called.
      || module.rebound_by_functions.iter().any(|bound| bound == name)
      || module.names.module_names.iter().any(|bound| bound == "__getattr__")
      || name.starts_with("__") && name.ends_with("__")
  }

  /// Runs `import name`: each package on the way, then the module.
  fn import(&mut self, name: &str) -> Result<(), Failure> {
    let index = self.check.index;
    let mut prefix = String::new();
    let mut parent: Option<usize> = None;
    for part in name.split('.') {
      if !prefix.is_empty() {
        prefix.push('.');
      }
      prefix.push_str(part);
      let Some(id) = index.module(&prefix) else {
        parent = None;
        continue;
      };
      if self.status[id] == Status::NotStarted {
        self.run(id)?;
        // A submodule becomes an attribute of its package once it has run.
        if let Some(parent) = parent {
          self.bound[parent].insert(part.to_string());
        }
      }
      parent = Some(id);
    }
    Ok(())
  }

  fn bind(&mut self, id: usize, name: &str, module: Option<String>) {
    self.bound[id].insert(name.to_string());
    match module {
      Some(module) => self.aliases[id].insert(name.to_string(), module),
      None => self.aliases[id].remove(name),
    };
  }

  /// Runs module `id`'s body.
  fn run(&mut self, id: usize) -> Result<(), Failure> {
    let check = self.check;
    let module = &check.modules[id];
    // What does not parse is not known: it may bind anything, and is not run.
    if module.has_syntax_errors {
      self.status[id] = Status::Done;
      self.anything[id] = true;
      return Ok(());
    }
    self.status[id] = Status::Running;
    for step in &module.load_steps {
      match step {
        LoadStep::Import {
          module: name,
          asname,
          range,
        } => {
          self.at[id] = Some(*range);
          self.import(name)?;
          let project = check.index.contains(name);
          match asname {
            Some(asname) => self.bind(id, asname, project.then(|| name.clone())),
            None => {
              let top = name.split('.').next().unwrap_or(name);
              let project = check.index.contains(top);
              self.bind(id, top, project.then(|| top.to_string()));
            }
          }
        }
        LoadStep::ImportFrom {
          level,
          module: from,
          names,
        } => {
          let source = check.index.resolve(id, *level, from.as_deref());
          let Some(source) = source.filter(|source| check.index.contains(source)) else {
            for (name, asname, _) in names {
              if name == "*" {
                self.anything[id] = true;
              } else {
                self.bind(id, asname.as_ref().unwrap_or(name), None);
              }
            }
            continue;
          };
          self.at[id] = names.first().map(|(_, _, range)| *range);
          self.import(&source)?;
          let target = check.index.module(&source);
          for (name, asname, range) in names {
            let bound = asname.as_ref().unwrap_or(name);
            if name == "*" {
              self.anything[id] = true;
              continue;
            }
            // A submodule is imported, whether or not the package has finished.
            let submodule = format!("{source}.{name}");
            if check.index.contains(&submodule) {
              self.import(&submodule)?;
              self.bind(id, bound, Some(submodule));
              continue;
            }
            // One that is not a Python file of the project.
            if check.index.is_submodule(&source, name) {
              self.bind(id, bound, None);
              continue;
            }
            if let Some(target) = target
              && self.status[target] == Status::Running
              && !self.has(target, name)
            {
              return Err(Failure {
                module: id,
                range: *range,
                target,
                waiting: self.at[target],
                name: name.clone(),
                from_import: true,
              });
            }
            self.bind(id, bound, None);
          }
        }
        LoadStep::Binds(names) => {
          for name in names {
            self.bind(id, name, None);
          }
        }
        // `other.attr = ...` gives a module of the project the name.
        LoadStep::Store { base, attr } => {
          if let Some(held) = self.aliases[id].get(base)
            && let Some(target) = check.index.module(held)
          {
            self.bound[target].insert(attr.clone());
          }
        }
        LoadStep::Read { base, attr, range } => {
          let Some(held) = self.aliases[id].get(base) else {
            continue;
          };
          // Whether a submodule is an attribute yet is not followed.
          if check.index.contains(&format!("{held}.{attr}")) {
            continue;
          }
          if let Some(target) = check.index.module(held)
            && self.status[target] == Status::Running
            && !self.has(target, attr)
          {
            return Err(Failure {
              module: id,
              range: *range,
              target,
              waiting: self.at[target],
              name: attr.clone(),
              from_import: false,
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
    for cycle in &cycles {
      // Where importing each of its modules first fails, if it does.
      // A failure in another cycle, reached on the way, says nothing of this one.
      let failures: Vec<Option<Failure>> = cycle
        .iter()
        .map(|first| {
          let name = self.index.name(*first).to_string();
          Replay::new(self)
            .import(&name)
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
      let name = self.index.name(entry).to_string();
      let mut replay = Replay::new(self);
      if let Err(failure) = replay.import(&name) {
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
        None => Diagnostic::error("import::circular", message, failure.range).with_note(
          "the modules import each other, and this fails whichever of them is imported first",
        ),
        Some(entry) => {
          Diagnostic::warning("import::circular", message, failure.range).with_note(format!(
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
