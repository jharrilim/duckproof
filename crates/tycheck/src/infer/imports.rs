//! `import` statements. A module of the project is run the first time something imports it, as
//! Python does; anything outside the project is `Unknown`.

use diagnostics::{Diagnostic, Rule};
use hir::{Expr, ImportAlias};

use super::{DeclaredSeen, Flow, FnCtx, MODULE_STATEMENT_BUDGET, ModuleState, ToCheckAsDeclared, TyCheck};
use crate::heap::Mark;
use crate::stubs::StubVariable;
use crate::ty::Ty;
use diagnostics::TextSize;

impl<'m> TyCheck<'m> {
  /// Checks every module that nothing has imported yet.
  pub fn infer(&mut self) {
    // A file that another imports is run where it is imported, as it would be: the files
    // nothing imports go first. Run before them, it would be taken to start from a state
    // that the program never has it start from.
    let imported = self.imported_modules();
    let count = self.modules.len();
    let entry_points = (0..count).filter(|id| !imported[*id]);
    let order: Vec<usize> = entry_points
      .chain((0..count).filter(|id| imported[*id]))
      .collect();
    for id in order {
      // One whose import raised has run where it was imported: it runs again only where it is
      // imported again.
      if self.states[id] != ModuleState::NotStarted || self.imports.failed.contains(&id) {
        continue;
      }
      self.begin_program();
      let start = self.scope.heap.clone();
      self.imports.here.clear();
      self.run_again.here.clear();
      crate::heap::clear_wrote_unknown();
      self.imports.generation += 1;
      self.imports.order.clear();
      self.marks = vec![Mark::now()];
      self.mark_heaps = vec![start.clone()];
      self.budget.definition_work = 0;
      self.entry = (!imported[id]).then_some(id);
      self.run_module(id);
      let ran_as_script = self.entry == Some(id);
      self.entry = None;
      if !self.assigned.by_entry.is_empty() {
        self.assigned.by_entry.clear();
        self.assigned.generation += 1;
      }
      // The files are checked together, but running one is not a step in running the next:
      // each is a program, or part of one, in its own right. A module that the next file
      // imports must not look as this file left it, since the next file may never run this
      // one. Whatever of a module's state is not as the module's own body left it is forgotten.
      // The same goes for what its closures hold: a later file calling one must not find the
      // variables it closes over as this file left them, only as the body of the module that
      // made them did.
      let mut closures_put_back = Vec::new();
      for activation in self.scope.take_touched() {
        if self.scope.put_back_closed(activation, &self.made_closures) {
          closures_put_back.push(activation);
        }
      }
      // And for the objects: one that existed before this file ran, or that a module it
      // imported made, and was changed after that, is put back as it was then where only this
      // program's own code changed it, and forgotten where importing a module did (see
      // `Heap::put_back_changes`).
      let marks = std::mem::take(&mut self.marks);
      let mark_heaps = std::mem::take(&mut self.mark_heaps);
      let put_back = self.scope.heap.put_back_changes(&start, &marks, &mark_heaps);
      // It ran in that program only. Where it changed what was there before it, another
      // program importing it by a name not known may run it, and have it change that again,
      // where it cannot be run there as an import.
      let mut script = ScriptRun::default();
      self.programs.closures.extend(closures_put_back.iter().copied());
      if ran_as_script {
        script.closures = closures_put_back;
        script.changes = put_back;
        self.programs.ran_as_script_only.insert(id);
        if reads_own_name(&self.modules[id]) {
          self.programs.scripts_reading_name.insert(id);
        }
      }
      // And for what classes were given since they were made: the next program makes its own
      // classes, which hold what their bodies gave them, and what the modules it imports give
      // them where it imports them (see `import_again`). What this one gave them is kept for
      // what runs once every program has, which may run in any of them.
      let written = self.scope.take_class_attrs();
      if ran_as_script {
        script.class_writes = written.iter().map(|(key, _)| key.clone()).collect();
      }
      self.programs.class_writes.extend(written);
      // A module's variables are put back as its body left them: the next program imports it
      // afresh, and what the modules it imports write there is written again as it does (see
      // `TyCheck::import_again`).
      for module in 0..self.modules.len() {
        if let Some(snapshot) = self.pristine[module].clone() {
          for name in self.scope.module_changes(module, &snapshot) {
            if ran_as_script {
              script.module_writes.push((module, name.clone()));
            }
            self.programs.module_writes.insert((module, name), ());
          }
          self.scope.put_back_module(module, &snapshot);
        }
      }
      let did = self.end_program();
      if ran_as_script {
        // Of what it did, what the modules it imported did as they ran is done again from their
        // records wherever it may be: only what its own code did is the script's.
        let imported: Vec<&ModuleRun> = self
          .imports
          .here
          .iter()
          .filter(|module| **module != id)
          .filter_map(|module| self.imports.runs[*module].as_deref())
          .collect();
        let theirs = merged_did(imported.iter().map(|run| (&run.functions, &run.classes, &run.assigned)));
        let theirs_functions: crate::hash::HashMap<usize, FunctionHandled> =
          theirs.functions.into_iter().collect();
        let theirs_classes: crate::hash::HashMap<usize, ClassFacts> =
          theirs.classes.into_iter().collect();
        let theirs_assigned: crate::hash::HashSet<String> = theirs.assigned.into_iter().collect();
        let own = RunDid {
          functions: did
            .functions
            .into_iter()
            .map(|(function, handled)| {
              let theirs = theirs_functions.get(&function).copied().unwrap_or_default();
              (function, handled.minus(theirs))
            })
            .filter(|(_, handled)| *handled != FunctionHandled::default())
            .collect(),
          classes: did
            .classes
            .into_iter()
            .filter_map(|(class, facts)| match theirs_classes.get(&class) {
              Some(theirs) => facts.minus(theirs).map(|facts| (class, facts)),
              None => facts.minus(&ClassFacts::default()).map(|facts| (class, facts)),
            })
            .collect(),
          assigned: did
            .assigned
            .into_iter()
            .filter(|name| !theirs_assigned.contains(name))
            .collect(),
        };
        script.did = std::rc::Rc::new(own);
        self.programs.script_runs.insert(id, script);
      }
    }
    // What runs from here on may run in any of the programs: it has what any of them did.
    self.after_programs();
    // What is checked from here on is checked of every file at once: whatever any of them
    // may assign. A class holds what each program gave it, which is not known where it
    // differs from what its body gave it.
    for ((class, attr), value) in std::mem::take(&mut self.programs.class_writes) {
      let info = &mut self.classes[class];
      match info.attrs.get_mut(&attr) {
        Some(existing) if *existing == value => {}
        Some(existing) => *existing = Ty::External,
        // Taken out on some path, and never there.
        None if value == Ty::Never => {}
        None => {
          info.opaque = true;
          info.attrs.insert(attr, Ty::External);
        }
      }
    }
    for id in 0..self.modules.len() {
      self.note_assigned(id, None);
    }
    self.release_after_import();
    self.check_main_blocks();
    self.check_those_as_declared();
    self.check_self_calls();
    self.check_late_calls();
    self.check_names();
    self.check_load_order();
    self.add_found_as_declared();
    if std::env::var_os("DUCKPROOF_REMEMBER_STATS").is_some() {
      let stats = &self.remembering.stats;
      eprintln!(
        "remembered calls: {} taken again, {} kept, {} not kept; looked for and missed (not kept, arguments, state, class, object): {:?}",
        stats.taken, stats.kept, stats.not_kept, stats.missed
      );
    }
  }

  /// For each file of the project, whether another file imports it.
  pub(super) fn imported_modules(&self) -> Vec<bool> {
    let mut imported = vec![false; self.modules.len()];
    for importer in 0..self.modules.len() {
      for target in self.import_targets(importer) {
        imported[target] = true;
      }
    }
    imported
  }

  /// For each module of the project, the modules whose statements import it.
  fn importers(&self) -> &Vec<Vec<usize>> {
    self.imports.importers.get_or_init(|| {
      let mut importers = vec![Vec::new(); self.modules.len()];
      for importer in 0..self.modules.len() {
        for target in self.import_targets(importer) {
          importers[target].push(importer);
        }
      }
      importers
    })
  }

  /// The modules of the project the statements of module `importer` import.
  fn import_targets(&self, importer: usize) -> Vec<usize> {
    let module = &self.modules[importer];
    let mut imported = Vec::new();
    {
      for import in &module.imports {
        let Some(source) = self
          .index
          .resolve(importer, import.level, import.module.as_deref())
        else {
          continue;
        };
        // The packages it is in are imported with it, and a name imported from a package may
        // be a module in it.
        let mut names: Vec<String> = import
          .names
          .iter()
          .map(|name| format!("{source}.{name}"))
          .collect();
        let mut package = source.as_str();
        names.push(source.clone());
        while let Some((outer, _)) = package.rsplit_once('.') {
          names.push(outer.to_string());
          package = outer;
        }
        for name in names {
          if let Some(target) = self.index.module(&name)
            && target != importer
            && !imported.contains(&target)
          {
            imported.push(target);
          }
        }
      }
    }
    imported
  }

  /// Runs the body of module `id`, from the module level of whatever is importing it. Whether
  /// it raised: it stopped at a statement that raises on every path.
  fn run_module(&mut self, id: usize) -> bool {
    // A file that does not parse is not run: what was recovered of it is not the program
    // (Python would run none of it, and Python 2 code is misread), so whatever it defines is
    // not known, and nothing is reported from it but its syntax errors and imports.
    if self.modules[id].has_syntax_errors {
      self.states[id] = ModuleState::Done;
      // It runs all the same, and what it assigns is not followed.
      self.note_assigned(id, None);
      return false;
    }
    self.states[id] = ModuleState::Running;
    // Run again (as a module after it ran as a program, after its import raised, or for real
    // after a run that may have been), its `def`s and class statements make functions and
    // classes afresh, with nothing done to them yet.
    if !self.imports.ran_before.insert(id) {
      self.make_afresh(id);
    }
    self.imports.unseen_runs.remove(&id);
    self.imports.here.insert(id);
    self.imports.generation += 1;
    let started = (self.scope.heap.clone(), self.imports.order.len(), self.scope.class_attrs());
    let classes_before = self.classes.len();
    let facts_before = (self.entry != Some(id)).then(|| self.run_facts());
    let modules_before = (self.entry != Some(id)).then(|| self.scope.snapshot_modules());
    let closures_before = (self.entry != Some(id)).then(|| self.scope.snapshot_closed());
    self.imports.order.push(id);
    // What running it gives up on is reached while it is imported, from its start: not from
    // whatever the module importing it last worked out.
    let sites = crate::heap::enter_module_site(id);
    let importer = (self.module, self.current);
    let fn_stack = std::mem::take(&mut self.fn_stack);
    let ways_out = std::mem::take(&mut self.ways_out);
    let catching = std::mem::take(&mut self.raising.catching);
    // A `try` around the import is the importer's: the module's own statements are not where
    // its handlers start from (the import statement is), and they run with another module's
    // namespace.
    let try_states = std::mem::take(&mut self.raising.try_states);
    let caught = self.raising.caught.take();
    let qualname = std::mem::take(&mut self.qualname);
    // Imported from inside a call or a class body: the module runs as it does in Python, in
    // a namespace of its own, with nothing of the code that imports it in view, and its own
    // calls are calls from module level.
    let nested = !self.scope.at_module_level();
    // Every run is recorded, at module level too: one imported by a module that runs inside a
    // call runs inside that call as much as the module does, and is put back with it.
    self.imports.ran.push(id);
    // What the calls it is inside found to fail is theirs to report, not the module's.
    let following = std::mem::take(&mut self.following);
    let importer_frame = match nested {
      true => {
        self.scope.enter_call(id, 0, true);
        None
      }
      false => Some(self.scope.switch_module(id)),
    };

    self.module = &self.modules[id];
    self.current = id;
    self.fn_stack.push(FnCtx::default());
    let module = self.module;
    self.bind_module_dunders(id);
    let budget = (self.budget.fuel, self.budget.exhausted);
    // What running it may take is what it is given imported at module level, whatever is
    // left of the call it is imported in (its tests are run within it).
    if following.depth > 0 {
      (self.budget.fuel, self.budget.exhausted) = (MODULE_STATEMENT_BUDGET, false);
    }
    let closed_before = self.scope.closed_activations();
    let mut finished = true;
    // Its body changes what it changes as any program importing it would, unless it is the
    // program's own file (9.1).
    let importing = self.entry != Some(id);
    if importing {
      crate::heap::enter_importing();
    }
    let wrote_from = crate::heap::wrote_unknown_mark();
    // What it reads, to tell where a later program would read otherwise.
    let recording = importing.then(crate::heap::start_recording);
    let (unknown_imports_from, carried_from) = (self.imports.by_unknown_name, self.imports.carried_reads.len());
    for (index, stmt) in module.body.iter().enumerate() {
      self.note_assigned(id, Some(index));
      self.relied.held_unseen.set(false);
      let (flow, gave_up) = self.with_budget(MODULE_STATEMENT_BUDGET, false, |this| {
        this.budget.exhausted = false;
        this.infer_stmt(stmt)
      });
      if importing
        && !gave_up
        && let Some(block) = block_as_main(module, stmt)
        && !self.imports.main_blocks.iter().any(|(queued, _)| *queued == id)
      {
        self.imports.main_blocks.push((id, block));
      }
      if gave_up {
        // What the statement did is not known.
        crate::heap::giving_up_for("changed by a statement of the module cut short by the limit on work", || {
          self.scope.forget_module()
        });
      }
      if flow == Flow::Exit && !gave_up {
        finished = false;
        break;
      }
    }
    self.commit_class_writes(id);
    let reads = recording.map(|recording| crate::heap::finish_recording(recording).0);
    if importing {
      crate::heap::leave_importing();
    }
    // Imported, it may have its tests run: by a test runner, not by the import. Run where an
    // import by a name not known may have imported it, it is only imported.
    if finished && self.speculating == 0 {
      self.run_tests(id);
    }
    (self.budget.fuel, self.budget.exhausted) = budget;

    self.pristine[id] = self.scope.snapshot_module(id);
    self
      .scope
      .keep_made(&closed_before, &mut self.made_closures);
    // What importing it did, to be done again where a later program imports it.
    if importing {
      let effects = self
        .scope
        .heap
        .effects_since(&started.0, &self.marks, &self.mark_heaps);
      let nested = self.imports.order[started.1 + 1..].to_vec();
      // And to the classes other modules made: their own were committed above.
      let class_writes = self
        .scope
        .class_attrs()
        .iter()
        .filter(|(key, value)| started.2.get(*key) != Some(*value))
        .map(|(key, value)| (key.clone(), started.2.get(key).cloned(), value.clone()))
        .collect();
      // And to the variables of other modules, those it imported included, from what their
      // bodies left there.
      let module_writes = match &modules_before {
        Some(before) => {
          let pristine = &self.pristine;
          let ran_since = &self.imports.order[started.1..];
          self.scope.module_writes_since(
            before,
            id,
            |module| pristine[module].clone(),
            ran_since,
            self.modules.len(),
          )
        }
        None => Vec::new(),
      };
      // And to the variables of the closures there were.
      let closure_writes = match &closures_before {
        Some(before) => self.scope.closed_writes_since(before),
        None => Vec::new(),
      };
      let RunDid { functions, classes, assigned } = match facts_before {
        Some(before) => self.run_facts_since(&before),
        None => Default::default(),
      };
      // The objects there were that it wrote into while nothing was known of them: what it
      // wrote is not kept in them, nor in what is done again of its run, but a program that
      // knows them has it there.
      let wrote_unknown: Vec<crate::ty::ObjId> = crate::heap::wrote_unknown_since(wrote_from)
        .into_iter()
        .filter(|object| started.0.holds_nothing_known(*object))
        .collect();
      // Run from what was not known (a module imported by a name not known, or names made
      // assignable on any class), what it did is what it did from that: the objects there
      // were that it read and held something not known, and where they are found.
      let lossy = self.imports.by_unknown_name != unknown_imports_from || !assigned.is_empty();
      let own = match (lossy, reads) {
        (true, Some(reads)) => self.unknown_read_paths(&started.0, &reads),
        _ => Vec::new(),
      };
      let mut read_unknown: Vec<ReadPath> = self.imports.carried_reads[carried_from..].to_vec();
      for path in own {
        if !read_unknown.contains(&path) {
          self.imports.carried_reads.push(path.clone());
          read_unknown.push(path);
        }
      }
      read_unknown.dedup();
      self.imports.generation += 1;
      self.imports.runs[id] = Some(std::rc::Rc::new(ModuleRun {
        read_unknown,
        wrote_unknown,
        effects,
        class_writes,
        nested,
        functions,
        classes,
        assigned,
        closure_writes,
        module_writes,
      }));
    }
    // What was done to the classes its body made is theirs, in every program that imports it.
    self.programs.class_base.resize(self.classes.len(), None);
    for class in 0..self.classes.len() {
      let made_here = match class < classes_before {
        true => self.classes[class].module == id,
        false => self.programs.class_base[class].is_none(),
      };
      if made_here {
        self.programs.class_base[class] = Some(ClassFacts::of(&self.classes[class]));
      }
    }
    self.marks.push(Mark::now());
    self.mark_heaps.push(self.scope.heap.clone());
    match importer_frame {
      Some(importer_frame) => {
        self.scope.switch_module(importer_frame);
      }
      None => self.scope.exit_call(),
    }
    self.following = following;
    (self.module, self.current) = importer;
    self.fn_stack = fn_stack;
    self.ways_out = ways_out;
    self.raising.catching = catching;
    self.raising.try_states = try_states;
    self.raising.caught = caught;
    self.qualname = qualname;
    crate::heap::leave_module_site(sites);
    self.states[id] = ModuleState::Done;
    !finished
  }

  /// Goes through the functions of every module as they are declared, now that every module has run
  /// and every class is known (see [`TyCheck::check_function_as_declared`]).
  fn check_those_as_declared(&mut self) {
    let mut waiting = std::mem::take(&mut self.declared.to_check);
    // Those that set attributes on their object first: what they give them is known so to the
    // rest.
    waiting.sort_by_key(|function| function.def.on_first.sites.is_empty());
    if waiting.is_empty() {
      return;
    }
    self.note_methods();
    let importer = (self.module, self.current);
    let mut frame = None;
    self.fn_stack.push(FnCtx::default());
    let mut done = Vec::with_capacity(waiting.len());
    for function in waiting {
      let (seen, found, writes) = self.check_one_as_declared(function.clone(), &mut frame);
      done.push((function, seen, found, writes));
    }
    // What a class's methods give its objects is known only once they have been gone through, so
    // one gone through before that is gone through again, as each function is checked against
    // all of what is declared whatever the order: those told something that is no longer so.
    for _ in 0..DECLARED_ROUNDS {
      let stale: Vec<usize> = (0..done.len())
        .filter(|index| {
          done[*index]
            .1
            .iter()
            .any(|(class, seen)| *self.attributes_declared_now(*class) != **seen)
        })
        .collect();
      if stale.is_empty() {
        break;
      }
      for index in stale {
        // What it found its assignments give, it finds again: each place, the first time it is
        // come to, is given what it gives now in place of what it gave. Until then, what it gave
        // is still what the function reads.
        self.declared.replacing = done[index].3.iter().copied().collect();
        let function = done[index].0.clone();
        let (seen, found, writes) = self.check_one_as_declared(function, &mut frame);
        (done[index].1, done[index].2, done[index].3) = (seen, found, writes);
        self.declared.replacing.clear();
      }
    }
    let suspects = self.late_suspects();
    for (function, _, found, _) in done {
      let module = self.functions[function.id].module;
      self.declared.found[module].extend(found);
      if suspects.contains(&function.id) {
        if self.current != module || frame.is_none() {
          let left = self.scope.switch_module(module);
          frame.get_or_insert(left);
          (self.module, self.current) = (&self.modules[module], module);
        }
        self.check_with_names_bound(function);
      }
    }
    self.fn_stack.pop();
    if let Some(frame) = frame {
      self.scope.switch_module(frame);
    }
    (self.module, self.current) = importer;
  }

  /// Goes through `function` as it is declared (see [`TyCheck::check_those_as_declared`]), in its
  /// module, which becomes the current one: what objects of each class it asked about were
  /// declared to have, and what it found.
  fn check_one_as_declared(
    &mut self,
    function: ToCheckAsDeclared<'m>,
    frame: &mut Option<usize>,
  ) -> (DeclaredSeen, Vec<Diagnostic>, Vec<(usize, TextSize)>) {
    let module = self.functions[function.id].module;
    if self.current != module || frame.is_none() {
      let left = self.scope.switch_module(module);
      frame.get_or_insert(left);
      (self.module, self.current) = (&self.modules[module], module);
      self.declared.work = 0;
    }
    let reported = self.declared.found[module].len();
    let outer = self.declared.seen.replace(Some(Vec::new()));
    let writes = std::mem::take(&mut self.declared.writes);
    let only_to_explain = self.check_function_as_declared(function);
    let seen = std::mem::replace(&mut *self.declared.seen.borrow_mut(), outer).unwrap_or_default();
    let mut found = self.declared.found[module].split_off(reported);
    if only_to_explain {
      found.retain(|finding| finding.rule == Rule::RevealType);
    }
    let mut written = std::mem::replace(&mut self.declared.writes, writes);
    written.sort();
    written.dedup();
    (seen, found, written)
  }

  /// Module `id`, imported, raised (5.4.1): it is taken out of `sys.modules`, so it has not
  /// been imported, and the next import runs its body again, from the start, in a namespace of
  /// its own. What it changed stays changed, and a class it made is not the one the next run
  /// makes.
  fn import_failed(&mut self, id: usize) {
    self.imports.failed.insert(id);
    self.states[id] = ModuleState::NotStarted;
    self.imports.runs[id] = None;
    self.imports.here.remove(&id);
    self.imports.generation += 1;
    self.scope.drop_module(id);
    let classes = &self.classes;
    self
      .defined
      .classes
      .retain(|_, class| classes[*class].module != id);
  }

  /// Goes through the blocks of the modules that something imports for running as the program
  /// (`python -m package.module`, `if __name__ == "__main__":`), once every program has run.
  /// That run is a program of its own, with a module of its own, `__main__`, whose body has run
  /// as the module's does where it is imported: each block runs from the state that body left
  /// its module in.
  fn check_main_blocks(&mut self) {
    let blocks = std::mem::take(&mut self.imports.main_blocks);
    if blocks.is_empty() {
      return;
    }
    let importer = (self.module, self.current);
    for (id, block) in blocks {
      let left = self.scope.switch_module(id);
      (self.module, self.current) = (&self.modules[id], id);
      // What is asked and found along the way is of this module's code alone.
      self.fn_stack.push(FnCtx::default());
      self.check_as_main(block);
      self.fn_stack.pop();
      self.scope.switch_module(left);
    }
    (self.module, self.current) = importer;
  }

  /// Goes through `block`, run in its module as the program, with `__name__` `"__main__"`.
  /// Nothing it does is taken to have happened: the state is put back after, and a module it
  /// imported first is not imported.
  fn check_as_main(&mut self, block: &'m [hir::Stmt]) {
    let outer = self.scope.clone();
    self.scope.define("__name__", Ty::Str(Some("__main__".into())));
    self.undo.marks.push(self.undo.log.len());
    self.undo.activation_marks.push(self.undo.activations.len());
    let wrote_unknown = crate::heap::wrote_unknown_mark();
    let (modules_run, run_order, imported_here) =
      (self.imports.ran.len(), self.imports.order.len(), self.imports.here.clone());
    let classes = self.classes.len();
    // As much work as a function definition gets: it is not this program's code.
    self.with_budget(super::DEFINITION_BUDGET, false, |this| {
      this.budget.exhausted = false;
      for stmt in block {
        if this.infer_stmt(stmt) == Flow::Exit || this.budget.exhausted {
          break;
        }
      }
    });
    self.scope = outer;
    crate::heap::forget_wrote_unknown_since(wrote_unknown);
    self.undo_definition();
    let ran: Vec<usize> = self.imports.ran.drain(modules_run..).collect();
    self.imports.order.truncate(run_order);
    self.imports.here = imported_here;
    for &module in &ran {
      self.states[module] = ModuleState::NotStarted;
      self.imports.runs[module] = None;
      self.pristine[module] = None;
      self.imports.failed.remove(&module);
    }
    if !ran.is_empty() {
      self.imports.generation += 1;
    }
    // What their class statements made is not what their runs where they are imported make.
    self.defined.classes.retain(|_, class| *class < classes);
  }

  /// What Python puts in module `id`'s namespace before its body runs (5.4.4): `__name__`,
  /// its dotted name; `__package__`, the package it is in (itself for a package's
  /// `__init__`, `""` at the top level); `__doc__`, its docstring or `None`; `__file__`, a path.
  /// A file nothing in the project imports is an entry point, executed as the program itself:
  /// its `__name__` is `"__main__"`, so its `if __name__ == "__main__":` block runs, and one
  /// imported runs as an import, where that block does not. An entry point's `__package__` is
  /// `None` when it is run as a file, or its package when run with `-m`: either. Python 2 sets
  /// `__package__` only where a relative import has, so there it may be `None` too.
  fn bind_module_dunders(&mut self, id: usize) {
    let name = self.index.name(id).to_string();
    let package = match self.index.is_package(id) {
      true => name.clone(),
      false => name.rsplit_once('.').map_or(String::new(), |(package, _)| package.to_string()),
    };
    let entry = self.entry == Some(id);
    let python2 = self.python.0 < 3 || self.modules[id].python2;
    let dunder_name = match entry {
      true => Ty::Str(Some("__main__".into())),
      false => Ty::Str(Some(name.into())),
    };
    let dunder_package = match entry || python2 {
      true => Ty::union([Ty::Str(Some(package.into())), Ty::None]),
      false => Ty::Str(Some(package.into())),
    };
    let module = &self.modules[id];
    let doc = match module.body.first() {
      Some(hir::Stmt::Expr(expr)) => match &module.exprs[*expr] {
        hir::Expr::Str(text) => Ty::Str(Some(text.clone().into())),
        _ => Ty::None,
      },
      _ => Ty::None,
    };
    for (dunder, value) in [
      ("__name__", dunder_name),
      ("__package__", dunder_package),
      ("__doc__", doc),
      ("__file__", Ty::Str(None)),
    ] {
      self.scope.set_module_variable(id, dunder, value);
    }
  }

  /// The state is put back as `before`, taken when `Imports::ran` was `mark` long: what ran
  /// since (a call put back and handled whole, a hook whose effects are not kept, a test) has
  /// not happened, as far as what is now known goes. Modules first run since then are put back
  /// with it (see `TyCheck::unrun_modules`), since `before` has no namespace for them.
  pub(super) fn put_back_scope(&mut self, before: crate::scope::Scope, mark: usize) {
    self.scope = before;
    self.unrun_modules(mark);
  }

  /// The call from module level that modules `modules_run[mark..]` first ran in is put back
  /// as it was before it started, and handled whole: the modules have not run, as far as what
  /// is now known goes, but they may have run there, unseen, and changed what any module
  /// holds. They are run again, from scratch, where they are next imported, and hold nothing
  /// known then (see `Imports::unrun`); what the modules that have run hold is given up on.
  pub(super) fn unrun_modules(&mut self, mark: usize) {
    if self.imports.ran.len() <= mark {
      return;
    }
    let unrun: Vec<usize> = self.imports.ran.drain(mark..).collect();
    for &id in &unrun {
      self.states[id] = ModuleState::NotStarted;
      self.imports.runs[id] = None;
      self.imports.here.remove(&id);
      self.imports.generation += 1;
      self.imports.unrun.insert(id);
    }
    // A class statement run again is a class of its own, not one these runs made.
    let classes = &self.classes;
    self
      .defined
      .classes
      .retain(|_, class| !unrun.contains(&classes[*class].module));
    self.imported_by_name_as_run(&None);
  }

  /// What the classes module `id` made were given while its body ran, its metaclass making
  /// them above all, is what they hold as the module leaves them: theirs from now on, for
  /// every file that imports the module, and not only on this path.
  fn commit_class_writes(&mut self, id: usize) {
    for class in 0..self.classes.len() {
      if self.classes[class].module != id {
        continue;
      }
      for name in self.scope.class_attr_names(class) {
        let Some(value) = self.scope.class_attr(class, &name).cloned() else {
          continue;
        };
        self.remembering.world_epoch += 1;
        let info = &mut self.classes[class];
        match value {
          // Taken out of the namespace the class was made from.
          Ty::Never => {
            info.attrs.shift_remove(&name);
          }
          value => {
            info.attrs.insert(name.clone(), value);
          }
        }
        self.scope.forget_class_attr(class, &name);
      }
    }
  }

  /// Makes sure module `name` and the packages it is in have been run, if they are part of the
  /// project and this is a point where a module can be run. Whether importing it raises: one
  /// of them raised as it ran (5.4.1), and what comes after it was not imported.
  #[must_use]
  pub(super) fn load_module(&mut self, name: &str) -> bool {
    // A module runs where it is first imported, as Python runs it: at module level, in a
    // class body, or in a call being followed. Not in a loop's silent passes, where its
    // diagnostics would be lost or repeated, nor where a function's definition is checked,
    // which does not run its body: it is then run when the checker reaches it, and unknown
    // until it has been.
    let can_run = self.quiet == 0 && !self.scope.is_forgetting();
    if !can_run {
      // It may run here, and be changed, unseen: what it holds once it is run is not known.
      // Not where a definition is checked, which does not run its body: that is said of the
      // function, and holds if it is released before the module runs.
      let defining = self
        .scope
        .is_forgetting()
        .then(|| self.fn_stack.last().and_then(|ctx| ctx.func))
        .flatten();
      let mut prefix = String::new();
      for part in name.split('.') {
        if !prefix.is_empty() {
          prefix.push('.');
        }
        prefix.push_str(part);
        if let Some(id) = self.index.module(&prefix)
          && self.states[id] == ModuleState::NotStarted
        {
          // It may run here, unseen, and raise anything.
          self.may_raise_anything();
          match defining {
            Some(func) => {
              let imported = self.imports.in_body.entry(func).or_default();
              if !imported.contains(&id) {
                imported.push(id);
              }
            }
            // It may run here, and assign what it assigns: not so in a body being checked,
            // which runs only when the function does (8.7), where that is said.
            None => {
              self.imports.unrun.insert(id);
              self.note_assigned(id, None);
            }
          }
        }
        if let Some(id) = self.index.module(&prefix)
          && self.ran_elsewhere(id)
        {
          match defining {
            Some(func) => {
              let imported = self.imports.in_body.entry(func).or_default();
              if !imported.contains(&id) {
                imported.push(id);
              }
            }
            None => self.may_import_unseen(&[id], false),
          }
        }
      }
      return false;
    }
    let mut prefix = String::new();
    for part in name.split('.') {
      if !prefix.is_empty() {
        prefix.push('.');
      }
      prefix.push_str(part);
      let package = prefix
        .rsplit_once('.')
        .map(|(package, _)| package.to_string());
      // Run as `__main__` in an earlier program, it was not imported there: importing it here
      // runs its body, as a module of its own.
      if let Some(id) = self.index.module(&prefix)
        && self.states[id] == ModuleState::Done
        && !self.imports.here.contains(&id)
        && self.programs.ran_as_script_only.remove(&id)
      {
        self.states[id] = ModuleState::NotStarted;
        self.pristine[id] = None;
        self.scope.drop_module(id);
        // What it does imported is what it does here: what it did as a program is not.
        self.programs.script_runs.remove(&id);
      }
      // Run in an earlier program from what was not known there, and known here: run here
      // again, as Python runs it in each program (5.3.1).
      if let Some(id) = self.index.module(&prefix)
        && self.states[id] == ModuleState::Done
        && self.ran_elsewhere(id)
        && (self.run_again.here.contains(&id) || self.knows_more_than_its_run(id))
      {
        self.run_here_again(id);
      }
      let loads = self.index.module(&prefix).is_none_or(|id| self.states[id] == ModuleState::NotStarted);
      if let Some(id) = self.index.module(&prefix)
        && self.states[id] == ModuleState::NotStarted
      {
        let (before, mark) = (self.scope.heap.clone(), Mark::now());
        let classes_before = self.scope.class_attrs();
        let modules_before = self.scope.snapshot_modules();
        let closed_before = self.scope.snapshot_closed();
        let run_from = self.imports.order.len();
        let raised = self.run_module(id);
        self.ran_here_again(id);
        if raised {
          let closures = self.scope.closed_writes_since(&closed_before);
          self
            .run_again
            .closures
            .extend(closures.into_iter().map(|(activation, _, _)| (activation, ())));
          let pristine = &self.pristine;
          let writes = self.scope.module_writes_since(
            &modules_before,
            id,
            |module| pristine[module].clone(),
            &self.imports.order[run_from.min(self.imports.order.len())..],
            self.modules.len(),
          );
          self
            .run_again
            .module_writes
            .extend(writes.into_iter().map(|(key, _, _)| (key, ())));
          let changed = self.scope.heap.changed_objects_since(&before, mark);
          self.run_again.changes.extend(changed.into_iter().map(|object| (object, ())));
          let written: Vec<(usize, String)> = self
            .scope
            .class_attrs()
            .iter()
            .filter(|(key, value)| classes_before.get(*key) != Some(*value))
            .map(|(key, _)| key.clone())
            .collect();
          self.run_again.class_writes.extend(written.into_iter().map(|key| (key, ())));
          // And what it did to functions and classes.
          if let Some(run) = self.imports.runs[id].clone() {
            self.run_again.did.push(std::rc::Rc::new(RunDid {
              functions: run.functions.clone(),
              classes: run.classes.clone(),
              assigned: run.assigned.clone(),
            }));
          }
          self.import_failed(id);
          return true;
        }
        if self.imports.unrun.contains(&id) {
          self.scope.forget_module_data(id);
        }
      }
      if let Some(id) = self.index.module(&prefix)
        && self.ran_elsewhere(id)
      {
        self.import_again(id);
      }
      // Loading a submodule makes it an attribute of its package, over anything the package had
      // under that name (5.4.2). One already loaded is found in `sys.modules`, and what the package
      // has bound the name to since stays.
      if let Some(package) = package.and_then(|package| self.index.module(&package))
        && self.states[package] != ModuleState::NotStarted
        && self.index.contains(&prefix)
        && (loads || self.scope.module_variable(package, part).is_none())
      {
        let submodule = Ty::Module(prefix.clone().into());
        self.scope.set_module_variable(package, part, submodule);
      }
    }
    false
  }

  /// A module of the project may be imported here by a name not known (5.3, the name of
  /// `importlib.import_module`): one this program has not imported runs its body, and what
  /// that does is what the body does. One that has not run in any program yet has nothing
  /// that says what it does, so each is run here first, as importing it would run it (its own
  /// `__name__`, so no `__main__` block), from this program's state, and what it changed is
  /// kept, as it is for a module that ran in an earlier program. Nothing is reported from
  /// these runs: they are what may happen if the name is theirs. Each is then put back to not
  /// having run, and runs for real where it is imported by its name, or as a program of its
  /// own; until then, what it changed is what an import by a name not known may change (see
  /// `TyCheck::forget_changed_elsewhere`), and what it bound in the modules that had run is
  /// not known. A file that ran only as a program of its own, as `__main__`, and reads its own
  /// name, is run here as an import too, since that is what an import of it does, and is then put back as its program
  /// left it, with what the import changed kept for it (see `ScriptRun`).
  pub(super) fn run_modules_not_run(&mut self, reach: &super::library::importlib::Reach) {
    if self.quiet > 0 || self.scope.is_forgetting() || self.speculating > 0 {
      return;
    }
    let unrun: Vec<usize> = (0..self.modules.len())
      .filter(|id| {
        self.states[*id] == ModuleState::NotStarted
          && !self.imports.failed.contains(id)
          && !self.imports.unseen_runs.contains(id)
          && super::library::importlib::reaches(reach, *id)
      })
      .collect();
    // A file that ran as a program of its own, and has not been imported since, has run only
    // as `__main__`: imported, it runs as a module of its own, under its own name (5.3, 9.1),
    // which is not what its run as a program did where its code reads that name. Such a one is
    // run here as an import too, and put back after as it was.
    let scripts: Vec<usize> = (0..self.modules.len())
      .filter(|id| {
        self.states[*id] == ModuleState::Done
          && !self.imports.here.contains(id)
          && self.programs.ran_as_script_only.contains(id)
          && super::library::importlib::reaches(reach, *id)
          && self.programs.scripts_reading_name.contains(id)
          && self.programs.script_runs.contains_key(id)
      })
      .collect();
    if unrun.is_empty() && scripts.is_empty() {
      return;
    }
    let script_states: Vec<_> = scripts
      .iter()
      .map(|&id| (self.pristine[id].clone(), self.scope.snapshot_module(id)))
      .collect();
    let script_classes: Vec<((usize, u32), usize)> = self
      .defined
      .classes
      .iter()
      .filter(|(_, class)| scripts.contains(&self.classes[**class].module))
      .map(|(key, class)| (*key, *class))
      .collect();
    let mut script_runs: crate::hash::HashMap<usize, ScriptRun> = scripts
      .iter()
      .filter_map(|id| self.programs.script_runs.remove(id).map(|run| (*id, run)))
      .collect();
    let script_records: Vec<_> = scripts.iter().map(|&id| self.imports.runs[id].take()).collect();
    let bound: Vec<(usize, crate::scope::ModuleSnapshot)> = (0..self.modules.len())
      .filter(|id| self.states[*id] != ModuleState::NotStarted)
      .filter_map(|id| self.scope.snapshot_module(id).map(|snapshot| (id, snapshot)))
      .collect();
    let order = self.imports.order.len();
    let calls = self.imports.ran.len();
    let failed = self.imports.failed.clone();
    let imported_here = self.imports.here.clone();
    let heap = self.scope.heap.clone();
    let marks = self.marks.len();
    let states = self.states.clone();
    let remembered = std::mem::take(&mut self.remembering.calls);
    let cached: Vec<_> = self.functions.iter().map(|function| function.cached_results.clone()).collect();
    let handled: Vec<_> = self.functions.iter().map(FunctionHandled::of).collect();
    let released_after_import = self.released_after_import.clone();
    let closed = self.scope.snapshot_closed();
    self.speculating += 1;
    for &id in unrun.iter().chain(&scripts) {
      let runs = match scripts.contains(&id) {
        true => self.states[id] == ModuleState::Done && !self.imports.here.contains(&id),
        false => self.states[id] == ModuleState::NotStarted && !self.imports.failed.contains(&id),
      };
      if !runs {
        continue;
      }
      let name = self.index.name(id).to_string();
      // Whether it raises is for the import that may run it to say.
      let _ = self.load_module(&name);
    }
    self.speculating -= 1;
    // Each module these runs ran, nested imports and ones run before included (one whose
    // import raised, one an earlier such import ran), is put back to not having run.
    let unrun: Vec<usize> = (0..self.modules.len())
      .filter(|id| !scripts.contains(id) && (unrun.contains(id) || self.states[*id] != states[*id]))
      .collect();
    // What they changed is kept, as objects to give up on; the store goes back to what it
    // was, without what these runs made, which nothing that is left can reach.
    self.scope.heap = heap;
    // So do the calls remembered and the results kept, which may hold what they made.
    self.remembering.calls = remembered;
    for (function, results) in self.functions.iter_mut().zip(cached) {
      function.cached_results = results;
    }
    // A function their `def`s made is gone with the rest of what they made: what these runs
    // did with it (handed it to code not followed, set on it) was done to an object nothing
    // reaches now, not to the one the run for real makes from the same `def`.
    for (id, function) in self.functions.iter_mut().enumerate() {
      if unrun.contains(&function.module) || scripts.contains(&function.module) {
        handled.get(id).copied().unwrap_or_default().restore(function);
      }
    }
    let functions = &self.functions;
    self.released_after_import.retain(|id| {
      let module = functions[*id].module;
      released_after_import.contains(id) || !(unrun.contains(&module) || scripts.contains(&module))
    });
    self.marks.truncate(marks);
    self.mark_heaps.truncate(marks);
    self.imports.order.truncate(order);
    self.imports.ran.truncate(calls);
    // A module that ran in an earlier program, imported again by one of these, was not
    // imported here: what it does may still be done unseen.
    self.imports.here = imported_here;
    // What one whose run raised changed is among what modules that may run again change.
    self.imports.failed = failed;
    // What their class statements made is not what the runs for real make: those make
    // classes of their own, with nothing these runs did to them.
    let classes = &self.classes;
    self
      .defined
      .classes
      .retain(|_, class| {
        let module = classes[*class].module;
        !(unrun.contains(&module) || scripts.contains(&module))
      });
    self.defined.classes.extend(script_classes);
    // A file that ran as a program is as that program left it. What its run as an import did
    // is kept, as for a module that ran in an earlier program; what its run as a program did
    // is not what an import of it does, unless its import raised: then that is all there is.
    for (&id, ((pristine, frame), record)) in scripts.iter().zip(script_states.into_iter().zip(script_records)) {
      self.states[id] = ModuleState::Done;
      self.pristine[id] = pristine;
      if let Some(frame) = &frame {
        self.scope.restore_module(id, frame);
      }
      self.programs.ran_as_script_only.insert(id);
      if self.imports.runs[id].is_none() {
        self.imports.runs[id] = record;
        self.programs.script_runs.insert(id, script_runs.remove(&id).unwrap_or_default());
      }
    }
    for &id in &unrun {
      self.imports.unseen_runs.insert(id);
      self.pristine[id] = None;
      self.states[id] = ModuleState::NotStarted;
      self.scope.drop_module(id);
    }
    self.imports.generation += 1;
    for (module, snapshot) in &bound {
      self.scope.forget_module_changes(*module, snapshot);
    }
    // And what they did to the closures there were.
    for (activation, _, _) in self.scope.closed_writes_since(&closed) {
      self.scope.forget_closed(activation);
    }
  }

  /// Whether module `id` ran in an earlier program, and has not been imported in this one:
  /// importing it here does what it did there.
  pub(super) fn ran_elsewhere(&self, id: usize) -> bool {
    let ran = match self.states[id] {
      ModuleState::Done => !self.imports.here.contains(&id),
      // Run where an import by a name not known may have imported it.
      ModuleState::NotStarted => self.imports.unseen_runs.contains(&id),
      _ => false,
    };
    ran && self.imports.runs[id].is_some()
  }

  /// Whether what module `id`'s run, in an earlier program, did is not what its body does
  /// here, where something is known of what it wrote: an object it wrote into while nothing
  /// was known of it there, or one this program has changed otherwise than the run found it,
  /// which doing again what it did would give up on.
  fn knows_more_than_its_run(&self, id: usize) -> bool {
    let Some(run) = &self.imports.runs[id] else {
      return false;
    };
    run
      .wrote_unknown
      .iter()
      .any(|object| self.scope.heap.knows_something_of(*object))
      || self.scope.heap.redo_gives_up(&run.effects)
      || run.read_unknown.iter().any(|path| self.read_differs_here(path))
  }

  /// Where the objects there were before a run, read by it (`reads`), held something not
  /// known at its end: each found from a module variable, directly or through one attribute
  /// of the instance it holds. One not found so is left out.
  fn unknown_read_paths(&self, before: &crate::heap::Heap, reads: &[crate::ty::ObjId]) -> Vec<ReadPath> {
    let mut wanted: crate::hash::HashMap<crate::ty::ObjId, (usize, Vec<String>)> = reads
      .iter()
      .filter(|object| before.has_live(**object))
      .filter_map(|object| {
        let (class, unknown) = self.scope.heap.instance_unknowns(*object)?;
        (!unknown.is_empty()).then_some((*object, (class, unknown)))
      })
      .collect();
    let mut paths = Vec::new();
    if wanted.is_empty() {
      return paths;
    }
    fn refs(value: &Ty, found: &mut Vec<crate::ty::ObjId>) {
      match value {
        Ty::Ref(object) => found.push(object.id),
        Ty::Union(members) => members.iter().for_each(|member| refs(member, found)),
        _ => {}
      }
    }
    let mut take = |object: crate::ty::ObjId, module: usize, name: &str, attrs: Vec<String>, paths: &mut Vec<ReadPath>| {
      if let Some((class, unknown)) = wanted.remove(&object) {
        paths.push(ReadPath { module, name: name.to_string(), attrs, class, unknown });
      }
    };
    for module in 0..self.modules.len() {
      for (name, value) in self.scope.module_vars(module) {
        let mut held = Vec::new();
        refs(value, &mut held);
        for object in held {
          take(object, module, name, Vec::new(), &mut paths);
          let Some((_, _)) = self.scope.heap.instance_unknowns(object) else {
            continue;
          };
          for attr in self.instance_attr_names(object) {
            let mut inner = Vec::new();
            if let Some(value) = self.scope.heap.instance_attr(object, &attr) {
              refs(value, &mut inner);
            }
            for target in inner {
              take(target, module, name, vec![attr.clone()], &mut paths);
            }
          }
        }
      }
    }
    paths
  }

  /// The names of the attributes instance `object` holds, as the store has it now.
  fn instance_attr_names(&self, object: crate::ty::ObjId) -> Vec<String> {
    let mut names = Vec::new();
    self.scope.heap.each_instance_attr(object, |name, _| names.push(name.to_string()));
    names
  }

  /// Whether what `path` reaches here is otherwise than where the run that read it ran: an
  /// instance of another class, or one that holds something known in an attribute it held
  /// nothing known of there. Not where the path is not found here.
  fn read_differs_here(&self, path: &ReadPath) -> bool {
    if !self.scope.has_run(path.module) {
      return false;
    }
    let Some(mut value) = self.scope.module_variable(path.module, &path.name) else {
      return false;
    };
    for attr in &path.attrs {
      let Ty::Ref(object) = value else {
        return false;
      };
      let Some(held) = self.scope.heap.instance_attr(object.id, attr) else {
        return false;
      };
      value = held;
    }
    let Ty::Ref(object) = value else {
      return false;
    };
    let Some((class, unknown)) = self.scope.heap.instance_unknowns(object.id) else {
      return false;
    };
    class != path.class
      || path.unknown.iter().any(|attr| {
        !unknown.contains(attr) && self.scope.heap.instance_attr(object.id, attr).is_some()
      })
  }

  /// Module `id`, which ran in an earlier program, runs here again where this program imports
  /// it, from what this program holds: Python runs a module's body in each program that
  /// imports it (5.3.1, 9.1). The modules that import it and ran in an earlier program hold
  /// what that run made: they are run again too where this program imports them.
  fn run_here_again(&mut self, id: usize) {
    let before = self.scope.module_variables(id);
    self.run_again.before_here.insert(id, before);
    self.states[id] = ModuleState::NotStarted;
    self.pristine[id] = None;
    self.scope.drop_module(id);
  }

  /// Module `id` has run again in this program (see `TyCheck::run_here_again`). Its classes
  /// and functions are the ones its earlier run made, made afresh; an object its variables
  /// held is not: this run made another in its place. A module that imports it, ran in an
  /// earlier program and holds such an object is run again too where this program imports it,
  /// as Python would import it here, from this run's objects.
  fn ran_here_again(&mut self, id: usize) {
    let Some(before) = self.run_again.before_here.remove(&id) else {
      return;
    };
    let mut replaced = Vec::new();
    for (name, held) in &before {
      if self.scope.module_variable(id, name) != Some(held) {
        held.objects(&mut replaced);
      }
    }
    if replaced.is_empty() {
      return;
    }
    let importers: Vec<usize> = self.importers()[id]
      .iter()
      .copied()
      .filter(|&importer| {
        self.states[importer] == ModuleState::Done && self.ran_elsewhere(importer)
      })
      .filter(|&importer| {
        self.scope.module_variables(importer).values().any(|value| {
          let mut held = Vec::new();
          value.objects(&mut held);
          held.iter().any(|object| replaced.contains(object))
        })
      })
      .collect();
    self.run_again.here.extend(importers);
  }

  /// Module `id` ran in an earlier program and is imported in this one, where it is not run
  /// again (5.3.1): what its body did there is done here, and so is what the modules it first
  /// imported there did, which count as imported here too. An object this program has changed
  /// otherwise than the body found it is given up on: what the body does to it here is not
  /// known.
  fn import_again(&mut self, id: usize) {
    self.imports.here.insert(id);
    self.imports.generation += 1;
    let Some(run) = self.imports.runs[id].clone() else {
      return;
    };
    self.imports.carried_reads.extend(run.read_unknown.iter().cloned());
    self.imports.here.extend(run.nested.iter().copied());
    self.imports.generation += 1;
    // What its run handed to code not followed is handed on here too, and what it made
    // assignable on any class may be assigned.
    self.do_again(&run.functions, &run.classes, &run.assigned);
    for ((module, name), before, after) in &run.module_writes {
      let now = self.scope.module_variable(*module, name).cloned();
      if now.as_ref() == Some(after) {
        continue;
      }
      // Written otherwise by this program than where the run started from: either.
      let value = match now == *before {
        true => after.clone(),
        false => Ty::External,
      };
      self.scope.set_module_variable(*module, name, value);
    }
    for ((class, attr), before, after) in &run.class_writes {
      let now = self.scope.class_attr(*class, attr).cloned();
      if now.as_ref() == Some(after) {
        continue;
      }
      if now == *before {
        let held = self.own_class_attribute(*class, attr);
        self.scope.note_class_attr_before(*class, attr, held);
        self.scope.set_class_attr(*class, attr, after.clone());
      } else {
        crate::heap::giving_up_for(
          "given by importing a module, where this program had given it otherwise",
          || self.class_attr_written_again(*class, attr),
        );
      }
    }
    for (activation, before, after) in &run.closure_writes {
      let now = self.scope.closed_env(*activation);
      if now.as_ref() == Some(after) {
        continue;
      }
      // Changed otherwise by this program than where the run started from: either.
      match now.as_ref() == Some(before) {
        true => self.scope.set_closed_env(*activation, after),
        false => crate::heap::giving_up_for(
          "closed over by a function a module changed as it was imported, where this program had changed it otherwise",
          || self.scope.forget_closed(*activation),
        ),
      }
    }
    let changed = self.scope.heap.redo(&run.effects);
    if !changed.is_empty() {
      crate::heap::giving_up_for(
        "changed by importing a module, where this program had changed it otherwise",
        || {
          for object in changed {
            self.scope.heap.forget(object);
          }
        },
      );
    }
  }

  /// What a run did to functions and classes that is not followed is done here too: what it
  /// handed to code not followed, renamed, gave attributes under names not known, and the
  /// like; and the names it made assignable on any class may be assigned.
  pub(super) fn do_again(
    &mut self,
    functions: &[(usize, FunctionHandled)],
    classes: &[(usize, ClassFacts)],
    assigned: &[String],
  ) {
    for &(function, handled) in functions {
      let now = FunctionHandled::of(&self.functions[function]);
      let then = now.or(handled);
      if then == now {
        continue;
      }
      then.restore(&mut self.functions[function]);
      if then.released && !now.released {
        self.note_assigned_by_body(function);
      }
      self.remembering.function_epoch += 1;
    }
    let mut changed = false;
    for (class, facts) in classes {
      changed |= facts.apply(&mut self.classes[*class]);
    }
    if changed {
      self.remembering.world_epoch += 1;
    }
    let mut grew = false;
    for name in assigned {
      grew |= self.assigned.so_far.insert(name.clone());
    }
    if grew {
      self.assigned.generation += 1;
    }
  }

  /// Module `id` runs again: nothing has been done yet to the functions and classes its body
  /// makes (see `run_module`).
  fn make_afresh(&mut self, id: usize) {
    for function in &mut self.functions {
      if function.module == id {
        FunctionHandled::default().restore(function);
      }
    }
    for class in 0..self.classes.len() {
      if self.classes[class].module == id {
        let info = &mut self.classes[class];
        info.replaced = false;
        info.handed_on = false;
        info.changed_in_project = false;
        info.set_by_name = false;
        info.volatile.clear();
        info.impure_writes.clear();
        info.why = None;
        info.attr_why.clear();
        if let Some(base) = self.programs.class_base.get_mut(class) {
          *base = None;
        }
      }
    }
  }

  /// Modules `modules`, which ran in an earlier program, may be imported here unseen, and do
  /// again what they did there: what that changed is given up on. Imported here, by a name not
  /// known, what it changed is not known from here on; imported `later`, by code not followed
  /// that may run at any time, it is lost.
  pub(super) fn may_import_unseen(&mut self, modules: &[usize], later: bool) {
    let runs: Vec<std::rc::Rc<ModuleRun>> = modules
      .iter()
      .filter(|id| self.ran_elsewhere(**id))
      .filter_map(|id| self.imports.runs[*id].clone())
      .collect();
    // What they did to functions and classes is done again.
    for run in &runs {
      self.do_again(&run.functions, &run.classes, &run.assigned);
    }
    // What they wrote in module variables, and in what closures close over, is written again:
    // not known.
    for run in &runs {
      for (activation, _, _) in &run.closure_writes {
        self.scope.forget_closed(*activation);
      }
      for ((module, name), _, _) in &run.module_writes {
        if self
          .scope
          .module_variable(*module, name)
          .is_some_and(|value| *value != Ty::External)
        {
          self.scope.set_module_variable(*module, name, Ty::External);
        }
      }
    }
    if runs
      .iter()
      .all(|run| run.effects.is_empty() && run.class_writes.is_empty())
    {
      return;
    }
    crate::heap::giving_up_for(
      "changed by a module that may be imported unseen, as it was in another program",
      || {
        for run in &runs {
          for ((class, attr), _, _) in &run.class_writes {
            match later {
              true => {
                if !self.classes[*class].volatile.contains(attr) {
                  self.class_attr_unknown(*class, attr);
                  self.classes[*class].volatile.push(attr.clone());
                }
              }
              // Given up on already, on this path.
              false if self.scope.class_attr(*class, attr) == Some(&Ty::External) => {}
              false => self.class_attr_written_again(*class, attr),
            }
          }
        }
      },
    );
    if runs.iter().all(|run| run.effects.is_empty()) {
      return;
    }
    crate::heap::giving_up_for(
      "changed by a module that may be imported unseen, as it was in another program",
      || match later {
        true => {
          let changed: Vec<Ty> = runs
            .iter()
            .flat_map(|run| run.effects.objects())
            .filter(|object| !self.scope.heap.is_lost(*object))
            .map(Ty::Ref)
            .collect();
          self.escape_all(&changed);
        }
        // Forgetting one twice does nothing more.
        false => {
          for run in &runs {
            for object in run.effects.objects() {
              self.scope.heap.forget(object);
            }
          }
        }
      },
    );
  }

  /// Every module that ran in an earlier program, and not in this one, may be imported here
  /// unseen, by a name not known: what they changed is not known from here on. What they
  /// changed is worked out once for each set of modules imported here: each one's record
  /// holds what the modules it imported first did too.
  pub(super) fn forget_changed_elsewhere(&mut self, reach: &super::library::importlib::Reach) {
    let reached = |id: usize| super::library::importlib::reaches(reach, id);
    let changes = match &self.imports.elsewhere_changes {
      Some((generation, changes)) if reach.is_none() && *generation == self.imports.generation => changes.clone(),
      _ => {
        let mut objects = Vec::new();
        let mut classes = Vec::new();
        let mut variables = Vec::new();
        let mut closures = Vec::new();
        let mut seen = crate::hash::HashSet::default();
        let mut seen_classes = crate::hash::HashSet::default();
        let mut seen_variables = crate::hash::HashSet::default();
        for id in 0..self.modules.len() {
          if !self.ran_elsewhere(id) || !reached(id) {
            continue;
          }
          let Some(run) = &self.imports.runs[id] else {
            continue;
          };
          objects.extend(run.effects.objects().filter(|object| seen.insert(object.id)));
          classes.extend(
            run
              .class_writes
              .iter()
              .map(|(key, _, _)| key)
              .filter(|key| seen_classes.insert((*key).clone()))
              .cloned(),
          );
          variables.extend(
            run
              .module_writes
              .iter()
              .map(|(key, _, _)| key)
              .filter(|key| seen_variables.insert((*key).clone()))
              .cloned(),
          );
          closures.extend(run.closure_writes.iter().map(|(activation, _, _)| *activation));
        }
        closures.sort_unstable();
        closures.dedup();
        // What they did to functions and classes, all at once.
        let runs: Vec<&ModuleRun> = (0..self.modules.len())
          .filter(|id| self.ran_elsewhere(*id) && reached(*id))
          .filter_map(|id| self.imports.runs[id].as_deref())
          .collect();
        let did = merged_did(runs.iter().map(|run| (&run.functions, &run.classes, &run.assigned)));
        let changes = std::rc::Rc::new(ElsewhereChanges {
          objects,
          classes,
          variables,
          closures,
          did,
        });
        if reach.is_none() {
          self.imports.elsewhere_changes = Some((self.imports.generation, changes.clone()));
        }
        changes
      }
    };
    // What they did to functions and classes is done again.
    self.do_again(&changes.did.functions, &changes.did.classes, &changes.did.assigned);
    let ElsewhereChanges {
      objects,
      classes,
      variables,
      closures,
      ..
    } = &*changes;
    // And in what closures close over.
    for activation in closures {
      self.scope.forget_closed(*activation);
    }
    // What they wrote in module variables is written again: not known.
    for (module, name) in variables {
      if self
        .scope
        .module_variable(*module, name)
        .is_some_and(|value| *value != Ty::External)
      {
        self.scope.set_module_variable(*module, name, Ty::External);
      }
    }
    if objects.is_empty() && classes.is_empty() {
      return;
    }
    crate::heap::giving_up_for(
      "changed by a module that may be imported unseen, as it was in another program",
      || {
        for object in objects {
          self.scope.heap.forget(*object);
        }
        for (class, attr) in classes {
          if self.scope.class_attr(*class, attr) != Some(&Ty::External) {
            self.class_attr_written_again(*class, attr);
          }
        }
      },
    );
  }

  /// The value of the module or package `name`: `Unknown` unless it is part of the project.
  pub(super) fn module_value(&self, name: &str) -> Ty {
    if self.index.contains(name) || self.stdlib.has_module(name) {
      Ty::Module(name.into())
    } else {
      Ty::External
    }
  }

  /// What `name` stands for in the annotations of module `module`, where that is only imported under
  /// `if TYPE_CHECKING:`: what the module it is imported from has under the name once every module
  /// has run. Nothing is imported to find it. `None` where no such import binds it, or what it
  /// binds is not known.
  pub(super) fn type_only(&self, module: usize, name: &str) -> Option<Ty> {
    // One such import may be of a name that is itself only imported so, and they may go round.
    const MAX_IMPORTS: usize = 8;
    let (mut module, mut name) = (module, name.to_string());
    for _ in 0..MAX_IMPORTS {
      let imported = self.names.type_only[module]
        .get_or_init(|| type_only_imports(&self.modules[module].body, &self.modules[module].exprs))
        .get(&name)?;
      let (level, from, attr) = match imported {
        TypeOnly::Module(name) => return Some(self.module_value(name)),
        TypeOnly::Name { level, from, name } => (*level, from.as_deref(), name),
      };
      let source = self.index.resolve(module, level, from)?;
      let submodule = format!("{source}.{attr}");
      let Some(target) = self.index.module(&source) else {
        return Some(match self.index.contains(&submodule) {
          true => self.module_value(&submodule),
          false => self.outside_attribute(&source, attr),
        });
      };
      match self.scope.module_variable(target, attr) {
        Some(held) if *held != Ty::External => return Some(held.clone()),
        _ if self.index.contains(&submodule) => return Some(self.module_value(&submodule)),
        _ => (module, name) = (target, attr.clone()),
      }
    }
    None
  }

  /// The type alias `name` means in module `module` (see [`hir::Module::type_aliases`]): one the
  /// module defines, or one it imports from a module of the project with `from ... import`,
  /// through other such imports. The module the alias is to be read in, and what it says.
  pub(super) fn type_alias(&self, module: usize, name: &str) -> Option<(usize, &'m hir::Annotation)> {
    let key = (module, name.to_string());
    let cached = self.type_aliases_found.borrow().get(&key).copied();
    let found = match cached {
      Some(found) => found,
      None => {
        let found = self.find_type_alias(module, name);
        self.type_aliases_found.borrow_mut().insert(key, found);
        found
      }
    };
    let (module, index) = found?;
    Some((module, &self.modules[module].type_aliases[index].1))
  }

  /// Whether `name`, at the top level of module `module` (or where it is imported from), is
  /// annotated `Any` there (`MISSING: Any = _MissingSentinel()`): whatever it holds, typing
  /// takes it to fit every annotation, as its author says it does.
  pub(super) fn declared_any(&self, module: usize, name: &str) -> bool {
    // An import may be of a name that is itself imported, and they may go round.
    const MAX_IMPORTS: usize = 8;
    let (mut module, mut name) = (module, name.to_string());
    for _ in 0..MAX_IMPORTS {
      let lowered: &'m hir::Module = &self.modules[module];
      let annotated = lowered.body.iter().find_map(|stmt| match stmt {
        hir::Stmt::Assign {
          target: hir::AssignTarget::Name(target),
          annotation: Some(annotation),
          ..
        } if *target == name => Some(annotation),
        _ => None,
      });
      if let Some(annotation) = annotated {
        return match annotation {
          hir::Annotation::Name(written) | hir::Annotation::Qualified(written) => {
            hir::last(written) == "Any"
          }
          _ => false,
        };
      }
      let Some((level, from, attr)) = imported_from(&lowered.body, &name) else {
        return false;
      };
      let Some(source) = self.index.resolve(module, level, from.as_deref()) else {
        return false;
      };
      let Some(next) = self.index.module(&source) else {
        return false;
      };
      (module, name) = (next, attr);
    }
    false
  }

  /// Whether `expr` reads a module-level name annotated `Any` (see [`TyCheck::declared_any`]):
  /// `MISSING`, or `utils.MISSING`.
  pub(super) fn reads_declared_any(&self, expr: hir::ExprId) -> bool {
    match &self.module.exprs[expr] {
      hir::Expr::Name(name) => {
        !self.scope.is_local(name) && self.declared_any(self.current, name)
      }
      hir::Expr::Attribute { object, attr } => match self.peek_name(*object) {
        Some(Ty::Module(module)) => self
          .index
          .module(&module)
          .is_some_and(|module| self.declared_any(module, attr)),
        _ => false,
      },
      _ => false,
    }
  }

  /// [`TyCheck::type_alias`], looked for: the module, and which of its aliases.
  fn find_type_alias(&self, module: usize, name: &str) -> Option<(usize, usize)> {
    // An import may be of a name that is itself imported, and they may go round.
    const MAX_IMPORTS: usize = 8;
    let (mut module, mut name) = (module, name.to_string());
    for _ in 0..MAX_IMPORTS {
      let lowered: &'m hir::Module = &self.modules[module];
      if lowered.nested_bound_names.contains(&name) {
        return None;
      }
      if let Some(index) = lowered.type_aliases.iter().position(|(alias, _)| *alias == name) {
        return Some((module, index));
      }
      // Bound only by the import: anything else may give the name something else.
      if lowered.rebound_names.contains(&name) {
        return None;
      }
      let (level, from, attr) = imported_from(&lowered.body, &name)?;
      let source = self.index.resolve(module, level, from.as_deref())?;
      module = self.index.module(&source)?;
      name = attr;
    }
    None
  }

  /// What `attr` of `module`, a module that is not the project's, is: a submodule, or a
  /// function or class of the standard library as its stub has it, or a variable of it as its
  /// stub declares it (`sqlite3.sqlite_version_info: tuple[int, int, int]`), taken on trust;
  /// else `Unknown`.
  pub(super) fn outside_attribute(&self, module: &str, attr: &str) -> Ty {
    // True to those that only read a program; false when it runs (Library Reference, `typing`).
    if attr == "TYPE_CHECKING" && hir::TYPING_MODULES.contains(&module) {
      return Ty::Bool(Some(false));
    }
    let submodule = format!("{module}.{attr}");
    if self.stdlib.has_module(&submodule) {
      return Ty::Module(submodule.into());
    }
    // One this file sets (`sys.stdout = ...`) is what it was set to, which is not followed.
    if self.module.assigned_attributes_not_on_self.iter().any(|set| set == attr)
      && self.stdlib.item(module, attr).is_none() {
      return Ty::External;
    }
    let key = (module.to_string(), attr.to_string());
    if let Some(known) = self.stub_values.borrow().get(&key) {
      return known.clone();
    }
    let value = match self.stdlib.item(module, attr) {
      Some(item) => self.stdlib.value(item),
      None => match self.stdlib.variable(module, attr) {
        Some((source, StubVariable::Typed(annotation))) => self
          .stub_type(&source, annotation, None, &[])
          .declared_deep(),
        Some((source, StubVariable::Read(lowered, read))) => self.stub_read(&source, lowered, read),
        Some((_, StubVariable::Value(literal))) => match literal {
          Expr::Int(value) => Ty::Int(Some(*value)),
          Expr::Str(value) => Ty::Str(Some(value.clone().into())),
          Expr::Bool(value) => Ty::Bool(Some(*value)),
          _ => Ty::External,
        }
        .declared(),
        None => Ty::External,
      },
    };
    self.stub_values.borrow_mut().insert(key, value.clone());
    value
  }

  /// What `read`, an attribute read from a name of stub module `source` (`_inst.shuffle`), gives
  /// as the module runs: the name as the stub has it, and each attribute read from it.
  fn stub_read(&self, source: &str, lowered: &hir::Module, read: &Expr) -> Ty {
    match read {
      Expr::Name(name) => self.outside_attribute(source, name),
      Expr::Attribute { object, attr } => {
        let held = self.stub_read(source, lowered, &lowered.exprs[*object]);
        match held {
          Ty::External => Ty::External,
          held => self.lookup_attribute(&held, attr).unwrap_or(Ty::External),
        }
      }
      _ => Ty::External,
    }
  }

  /// The type of `module.attr` for the project module or package `module`.
  pub(super) fn module_attribute(&self, module: &str, attr: &str) -> Ty {
    let variable = self
      .index
      .module(module)
      .filter(|id| self.states[*id] != ModuleState::NotStarted)
      .and_then(|id| self.scope.module_variable(id, attr));
    match variable {
      // Inside a function definition, the module's current values are not to be relied on.
      Some(_) if self.scope.is_forgetting() && self.may_be_bound_again(module, attr) => Ty::External,
      Some(ty) if self.scope.is_forgetting() => ty.forgotten(),
      Some(ty) => ty.clone(),
      // Not bound: what the module's `__getattr__` gives for it, as last asked.
      None if let Some(answer) = self
        .index
        .module(module)
        .and_then(|id| self.module_getattr.answers.get(&(id, attr.to_string()))) =>
      {
        answer.clone()
      }
      // A submodule is an attribute of its package once imported; we do not track whether it
      // has been, and anything else may be set in ways we do not model.
      None if self.index.module(module).is_none() && !self.index.contains(module) => {
        self.outside_attribute(module, attr)
      }
      // Read once the package is there, it is what a statement of the package's binds the name to, not the
      // submodule of that name (`from .Epoch import Epoch`, 5.4.2).
      None if self.scope.is_forgetting() && self.gives_submodule_another_meaning(module, attr) => Ty::External,
      None => self.module_value(&format!("{module}.{attr}")),
    }
  }

  /// Whether package `module` of the project binds `attr` to something other than its submodule of
  /// that name.
  fn gives_submodule_another_meaning(&self, module: &str, attr: &str) -> bool {
    let Some(id) = self.index.module(module) else {
      return false;
    };
    let lowered = &self.modules[id];
    let imports_it = |import: &hir::FromImport| {
      import.name == attr
        && self.index.resolve(id, import.level, import.module.as_deref()).as_deref() == Some(module)
    };
    lowered.bound_names.iter().any(|name| name == attr) && !lowered.names.from_imports.iter().any(imports_it)
  }

  /// Whether project module `module`, whose body is being run, may bind `attr` again before it is
  /// done, as more than one of its star imports gives the name, or one of them and a statement of its
  /// own (5.4.2, 7.11): a function defined now that reads it once the module is there finds the last.
  fn may_be_bound_again(&self, module: &str, attr: &str) -> bool {
    let Some(id) = self.index.module(module).filter(|id| self.states[*id] == ModuleState::Running) else {
      return false;
    };
    let lowered = &self.modules[id];
    let gives = |star: &&(u32, Option<String>)| self.star_gives(id, star, attr, &mut vec![id]);
    let given = lowered.names.star_imports.iter().filter(gives).count();
    given + usize::from(lowered.bound_names.iter().any(|name| name == attr)) > 1
  }

  /// Whether star import `star` of module `id` may bind `attr`: a name the module it is of binds, one of
  /// its submodules (5.4.2), or a name a star import there gives in turn.
  fn star_gives(&self, id: usize, star: &(u32, Option<String>), attr: &str, seen: &mut Vec<usize>) -> bool {
    let Some(source) = self.index.resolve(id, star.0, star.1.as_deref()) else {
      return false;
    };
    let Some(target) = self.index.module(&source).filter(|target| !seen.contains(target)) else {
      return false;
    };
    seen.push(target);
    let facts = &self.modules[target].names;
    match &facts.all_names {
      Some(listed) => listed.iter().any(|name| name == attr),
      None => {
        facts.module_names.iter().any(|name| name == attr)
          || self.index.contains(&format!("{source}.{attr}"))
          || facts.star_imports.iter().any(|star| self.star_gives(target, star, attr, seen))
      }
    }
  }

  /// Whether `module` is a module of the standard library that every build of the Python
  /// checked has, on every platform: its stub is there for that version, and it is not a C
  /// accelerator (`_json`), nor one the Library Reference says a build may lack or only some
  /// platforms have. Importing it does not fail (5.3).
  pub(super) fn stdlib_always_there(&self, module: &str) -> bool {
    let top = module.split('.').next().unwrap_or(module);
    if top.starts_with('_')
      || OPTIONAL_STDLIB.contains(&top)
      || OPTIONAL_STDLIB.contains(&module)
      || self.index.contains(module)
      || !self.stdlib.has_module(module)
    {
      return false;
    }
    match crate::stubs::module_versions(module) {
      Some((first, last)) => first <= self.python && last.is_none_or(|last| self.python <= last),
      None => false,
    }
  }

  /// `import a.b` binds `a`; `import a.b as c` binds `c` to `a.b`. Whether it raises: a
  /// module it imports raised as it ran.
  pub(super) fn infer_import(&mut self, aliases: &'m [ImportAlias]) -> bool {
    for alias in aliases {
      // A module outside the project may not be installed (5.3), unless it is part of every
      // build of the Python checked.
      if !self.index.contains(&alias.name) && !self.stdlib_always_there(&alias.name) {
        self.may_raise_import();
      }
      if self.load_module(&alias.name) {
        return true;
      }
      match &alias.asname {
        Some(asname) => {
          let value = self.module_value(&alias.name);
          self.bind(asname, value);
        }
        None => {
          let top = alias.name.split('.').next().unwrap_or(&alias.name);
          let value = self.module_value(top);
          self.bind(top, value);
        }
      }
    }
  false
  }

  /// `from module import name`: each name is a variable of the module, or a submodule.
  /// Whether it raises: a module it imports raised as it ran.
  pub(super) fn infer_import_from(
    &mut self,
    level: u32,
    module: Option<&str>,
    names: &'m [ImportAlias],
  ) -> bool {
    let resolved = self.index.resolve(self.current, level, module);
    let source = resolved.clone().filter(|name| self.index.contains(name));
    let Some(source) = source else {
      // Not part of the project: it may not be installed, nor bind the names (5.3, 7.11).
      // Unless it is part of every build of the Python checked, and its stub binds each name
      // there (as a submodule too): on that Python, the import does not fail, and a branch
      // for a Python without the name (`except ImportError:` around
      // `from functools import lru_cache`) does not run.
      let certain = resolved.as_deref().is_some_and(|from| {
        self.stdlib_always_there(from)
          && names.iter().all(|alias| {
            alias.name != "*"
              && (self.stdlib.item(from, &alias.name).is_some()
                || self.stdlib.variable(from, &alias.name).is_some()
                || self.stdlib_always_there(&format!("{from}.{}", alias.name)))
          })
      });
      if !certain {
        self.may_raise_import();
      }
      // What the standard library's stubs say it is, if anything.
      for alias in names.iter().filter(|alias| alias.name != "*") {
        let value = match &resolved {
          Some(from) => self.outside_attribute(from, &alias.name),
          None => Ty::External,
        };
        self.bind(alias.asname.as_ref().unwrap_or(&alias.name), value);
      }
      // Each public name, of which a builtin of the name is no longer seen (`from os import *`, `open`).
      if let Some(from) = &resolved
        && names.iter().any(|alias| alias.name == "*")
      {
        for name in hir::builtin_names() {
          if !self.stdlib.star_binds(from, name) {
            continue;
          }
          let value = self.outside_attribute(from, name);
          self.bind(name, value);
        }
      }
      return false;
    };
    if self.load_module(&source) {
      return true;
    }

    for alias in names {
      if alias.name == "*" {
        let target = self.index.module(&source);
        let listed = target.and_then(|id| self.modules[id].names.all_names.clone());
        let public: Vec<(String, Ty)> = match listed {
          // What its `__all__` lists, each as the module has it: a name it has defined so
          // far, or a submodule. One it has neither of makes the import fail, which is left
          // to the check of names.
          Some(listed) => {
            let variables = target
              .map(|id| self.scope.module_variables(id))
              .unwrap_or_default();
            let mut public = Vec::new();
            for name in listed {
              let ty = match variables.get(&name) {
                Some(ty) => ty.clone(),
                None => {
                  // A submodule is imported by being listed.
                  let submodule = format!("{source}.{name}");
                  if self.index.contains(&submodule) && self.load_module(&submodule) {
                    return true;
                  }
                  self.module_attribute(&source, &name)
                }
              };
              public.push((name, ty));
            }
            public
          }
          // Every public name the module has defined so far.
          None => target
            .map(|id| self.scope.module_variables(id))
            .unwrap_or_default()
            .into_iter()
            // Nor the checker's own temporaries, which Python cannot name.
            .filter(|(name, _)| !name.starts_with('_') && !name.starts_with('.'))
            .collect(),
        };
        for (name, ty) in public {
          if self.module.bound_names.contains(&name)
            && !self.names.star_shadowed[self.current].contains(&name)
          {
            self.names.star_shadowed[self.current].push(name.clone());
          }
          self.bind(&name, ty);
        }
        continue;
      }
      // A submodule is only loaded by importing it.
      let submodule = format!("{source}.{}", alias.name);
      if self.index.contains(&submodule) && self.load_module(&submodule) {
        return true;
      }
      // A name the module does not bind is asked of its `__getattr__` (PEP 562). One it is
      // not known to bind, nor a submodule, may raise `ImportError` (7.11).
      if let Some(target) = self.index.module(&source)
        && self.scope.module_binds(target, &alias.name) == Some(false)
      {
        self.ask_module_getattr(target, &alias.name);
      }
      if !self.index.contains(&submodule)
        && self
          .index
          .module(&source)
          .is_none_or(|target| self.scope.module_binds(target, &alias.name) != Some(true))
      {
        self.may_raise_import();
        // Certainly not there, nor a submodule Python finds that the checker does not read,
        // nor a name reaching into `sys.modules` may give it: `from` raises `ImportError`
        // (7.11), into a handler that catches it. Where nothing does, the check of names
        // reports it.
        if self.module_has(&source, &alias.name) == Some(false)
          && !self.index.is_submodule(&source, &alias.name)
          && self
            .index
            .module(&source)
            .is_some_and(|target| !self.given_attributes_unseen_through(target, true))
        {
          self.raises_into_handler(Rule::MissingName, true);
        }
      }
      let value = self.module_attribute(&source, &alias.name);
      self.bind(alias.asname.as_ref().unwrap_or(&alias.name), value);
    }
    false
  }
}

/// What an import under `if TYPE_CHECKING:` binds a name to (see [`TyCheck::type_only`]).
pub(super) enum TypeOnly {
  /// `import a.b as c`, or `import a.b`, which binds `a`.
  Module(String),
  /// `from ..from import name`.
  Name {
    level: u32,
    from: Option<String>,
    name: String,
  },
}

/// What the imports under `if TYPE_CHECKING:` at the top level of a module bind, by name.
fn type_only_imports(body: &[hir::Stmt], exprs: &la_arena::Arena<Expr>) -> crate::hash::HashMap<String, TypeOnly> {
  let mut found = crate::hash::HashMap::default();
  for stmt in body {
    let hir::Stmt::If { test, body, .. } = stmt else {
      continue;
    };
    let (Expr::Name(name) | Expr::Attribute { attr: name, .. }) = &exprs[*test] else {
      continue;
    };
    if name != "TYPE_CHECKING" {
      continue;
    }
    for stmt in body {
      match stmt {
        hir::Stmt::Import(aliases) => {
          for ImportAlias { name, asname } in aliases {
            let top = name.split('.').next().unwrap_or(name);
            let (bound, module) = match asname {
              Some(asname) => (asname.as_str(), name.as_str()),
              None => (top, top),
            };
            found.insert(bound.to_string(), TypeOnly::Module(module.to_string()));
          }
        }
        hir::Stmt::ImportFrom { level, module, names } => {
          for ImportAlias { name, asname } in names {
            let imported = TypeOnly::Name {
              level: *level,
              from: module.clone(),
              name: name.clone(),
            };
            found.insert(asname.as_ref().unwrap_or(name).clone(), imported);
          }
        }
        _ => {}
      }
    }
  }
  found
}

/// Where a run read an object there was before it, which held something not known: found
/// from module `module`'s variable `name`, through `attrs` of the instances on the way; an
/// instance of class `class`, holding nothing known in `unknown`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ReadPath {
  module: usize,
  name: String,
  attrs: Vec<String>,
  class: crate::ty::ClassId,
  unknown: Vec<String>,
}

/// What importing a module did in the program it first ran in (9.1, 5.3.1).
pub(super) struct ModuleRun {
  /// The objects there were that its body (and the modules it first imported) wrote into
  /// while nothing was known of them: given up on, or held by code not followed. What it
  /// wrote there is in none of its effects; where a later program knows one of them, doing
  /// again what the body did would leave it out (see `TyCheck::run_here_again`).
  pub(super) wrote_unknown: Vec<crate::ty::ObjId>,
  /// Where its body (and the modules it first imported, or did again) read objects there were
  /// that held something not known, in a run that did what it did from what was not known: a
  /// later program where one is otherwise runs it again (see `TyCheck::read_differs_here`).
  pub(super) read_unknown: Vec<ReadPath>,
  /// What its body did to the objects there were.
  pub(super) effects: crate::heap::Effects,
  /// What its body wrote on classes other modules made, by class and name: what this path had
  /// written there before (`None` for nothing, where the class held what its body gave it),
  /// and what the body left.
  pub(super) class_writes: Vec<((usize, String), Option<Ty>, Ty)>,
  /// The modules it imported that ran there for the first time, in the order they started.
  pub(super) nested: Vec<usize>,
  /// What it did to functions and classes that is not followed: the functions it handed to
  /// code not followed, renamed, replaced, and the like, and the classes it handed on, gave
  /// attributes under names not known, and the like, each with what it had done to it by the
  /// end; and the names it made assignable on any class.
  pub(super) functions: Vec<(usize, FunctionHandled)>,
  pub(super) classes: Vec<(usize, ClassFacts)>,
  pub(super) assigned: Vec<String>,
  /// What its body wrote in other modules' variables, by module and name: what was there
  /// before (`None` for nothing, where the module held what its body gave it), and what the
  /// body left.
  pub(super) module_writes: Vec<((usize, String), Option<Ty>, Ty)>,
  /// What its body did to the variables of closures there were before it ran, by the run they
  /// were kept for: what they held before, and what the body left.
  pub(super) closure_writes: Vec<(u32, crate::scope::ClosedEnv, crate::scope::ClosedEnv)>,
}

/// Whether module `module`'s code reads its own name: `__name__` (`__spec__` too), by name or
/// as a string (`globals()["__name__"]`). Run as `__main__`, that is all that differs from its
/// run as an import (5.3, 9.1), so one that does not runs the same way imported, as far as its
/// own code goes. What code elsewhere reads of it (the `__module__` of a class it makes) is
/// not looked for.
/// The statements a statement at a module's top level runs where the module is the program:
/// the body of `if __name__ == "__main__":`, or the `else` of `if __name__ != "__main__":` (and
/// with the two the other way round).
fn block_as_main<'m>(module: &hir::Module, stmt: &'m hir::Stmt) -> Option<&'m [hir::Stmt]> {
  let hir::Stmt::If { test, body, orelse } = stmt else {
    return None;
  };
  let Expr::Compare { op, lhs, rhs } = &module.exprs[*test] else {
    return None;
  };
  let is = |expr: hir::ExprId, name: &str| match &module.exprs[expr] {
    Expr::Name(found) | Expr::Str(found) => found.as_str() == name,
    _ => false,
  };
  if !((is(*lhs, "__name__") && is(*rhs, "__main__")) || (is(*lhs, "__main__") && is(*rhs, "__name__"))) {
    return None;
  }
  match op {
    hir::CompareOp::Eq => Some(body),
    hir::CompareOp::NotEq => Some(orelse),
    _ => None,
  }
}

pub(super) fn reads_own_name(module: &hir::Module) -> bool {
  module.exprs.iter().any(|(_, expr)| match expr {
    Expr::Name(name) | Expr::Str(name) => matches!(name.as_str(), "__name__" | "__spec__"),
    _ => false,
  })
}

/// What the modules that ran in an earlier program, and not in this one, changed there, from
/// their records: the objects, the attributes of classes and the module variables, by module
/// and name (see `TyCheck::forget_changed_elsewhere`).
pub(super) struct ElsewhereChanges {
  objects: Vec<crate::ty::ObjectRef>,
  classes: Vec<(usize, String)>,
  variables: Vec<(usize, String)>,
  closures: Vec<u32>,
  did: RunDid,
}

/// What several runs did to functions and classes, and the names they made assignable, as if
/// one run had done it all.
fn merged_did<'a>(
  runs: impl Iterator<
    Item = (
      &'a Vec<(usize, FunctionHandled)>,
      &'a Vec<(usize, ClassFacts)>,
      &'a Vec<String>,
    ),
  >,
) -> RunDid {
  let mut functions: crate::hash::IndexMap<usize, FunctionHandled> = Default::default();
  let mut classes: crate::hash::IndexMap<usize, ClassFacts> = Default::default();
  let mut assigned: indexmap::IndexSet<String, rustc_hash::FxBuildHasher> = Default::default();
  for (run_functions, run_classes, run_assigned) in runs {
    for &(id, handled) in run_functions {
      let entry = functions.entry(id).or_default();
      *entry = entry.or(handled);
    }
    for (id, facts) in run_classes {
      match classes.get_mut(id) {
        Some(entry) => entry.merge(facts),
        None => {
          classes.insert(*id, facts.clone());
        }
      }
    }
    assigned.extend(run_assigned.iter().cloned());
  }
  RunDid {
    functions: functions.into_iter().collect(),
    classes: classes.into_iter().collect(),
    assigned: assigned.into_iter().collect(),
  }
}

/// What a file that ran as a program of its own changed there of what there was before it ran:
/// the objects, the attributes of classes, and the module-level variables, by module and name.
#[derive(Default)]
pub(super) struct ScriptRun {
  pub(super) changes: Vec<crate::ty::ObjectRef>,
  pub(super) class_writes: Vec<(usize, String)>,
  pub(super) module_writes: Vec<(usize, String)>,
  /// The closures whose variables it changed, by the run they were kept for.
  pub(super) closures: Vec<u32>,
  /// What it did to functions and classes that is not followed, and the names it made
  /// assignable on any class.
  pub(super) did: std::rc::Rc<RunDid>,
}

/// What was done since a [`RunFacts`]: see [`TyCheck::run_facts_since`].
#[derive(Default)]
pub(super) struct RunDid {
  pub(super) functions: Vec<(usize, FunctionHandled)>,
  pub(super) classes: Vec<(usize, ClassFacts)>,
  pub(super) assigned: Vec<String>,
}

/// What lasts of a program's run, as it was at some point: see [`TyCheck::run_facts`].
pub(super) struct RunFacts {
  functions: Vec<FunctionHandled>,
  classes: Vec<ClassMark>,
  assigned: crate::hash::HashSet<String>,
}

/// The modules of the standard library a build of Python may lack, or that only some platforms
/// have (Library Reference: each module's "Availability", and the modules built only when
/// what they need is there), by their top-level name, or their whole name for a submodule.
/// How many times over functions gone through as they are declared are gone through again, at
/// most, for what was learned of the classes they use (see [`TyCheck::check_those_as_declared`]).
const DECLARED_ROUNDS: usize = 2;

const OPTIONAL_STDLIB: &[&str] = &[
  "audioop",
  "bz2",
  "crypt",
  "ctypes",
  "curses",
  "dbm",
  "ensurepip",
  "fcntl",
  "grp",
  "gzip",
  "idlelib",
  "lzma",
  "msilib",
  "msvcrt",
  "multiprocessing",
  "nis",
  "nt",
  "ossaudiodev",
  "posix",
  "pty",
  "pwd",
  "pyexpat",
  "readline",
  "resource",
  "spwd",
  "sqlite3",
  "ssl",
  "syslog",
  "termios",
  "tkinter",
  "turtle",
  "turtledemo",
  "tty",
  "venv",
  "winreg",
  "winsound",
  "xml.etree.cElementTree",
  "xml.parsers.expat",
  "zlib",
];

/// What was done to a function made by a `def` that may be put back as not having been run:
/// handed to code not followed, written on, renamed, replaced. Nothing, for one not made yet.
/// What a program did so lasts as long as the program (9.1).
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct FunctionHandled {
  released: bool,
  attrs_lost: bool,
  altered: bool,
  renamed: bool,
  replaced: bool,
}

impl FunctionHandled {
  fn of(function: &super::FuncInfo<'_>) -> Self {
    FunctionHandled {
      released: function.released,
      attrs_lost: function.attrs_lost,
      altered: function.altered,
      renamed: function.renamed,
      replaced: function.replaced,
    }
  }

  fn restore(self, function: &mut super::FuncInfo<'_>) {
    function.released = self.released;
    function.attrs_lost = self.attrs_lost;
    function.altered = self.altered;
    function.renamed = self.renamed;
    function.replaced = self.replaced;
  }

  /// What was done in this and not in `other`.
  fn minus(self, other: Self) -> Self {
    FunctionHandled {
      released: self.released && !other.released,
      attrs_lost: self.attrs_lost && !other.attrs_lost,
      altered: self.altered && !other.altered,
      renamed: self.renamed && !other.renamed,
      replaced: self.replaced && !other.replaced,
    }
  }

  /// What was done in either.
  fn or(self, other: Self) -> Self {
    FunctionHandled {
      released: self.released || other.released,
      attrs_lost: self.attrs_lost || other.attrs_lost,
      altered: self.altered || other.altered,
      renamed: self.renamed || other.renamed,
      replaced: self.replaced || other.replaced,
    }
  }
}

/// What was done to a class after it was made that is not followed: replaced, handed to code
/// not followed, given attributes under names not known, written by functions that may run at
/// any time. What its module's body did so is the class's, in every program that imports the
/// module; what a program's own code did lasts as long as the program (9.1).
#[derive(Clone, Default)]
pub(super) struct ClassFacts {
  opaque: bool,
  replaced: bool,
  handed_on: bool,
  changed_in_project: bool,
  set_by_name: bool,
  volatile: Vec<String>,
  impure_writes: Vec<String>,
  why: Option<std::rc::Rc<crate::heap::GivenUp>>,
  attr_why: crate::hash::HashMap<String, std::rc::Rc<crate::heap::GivenUp>>,
  /// What it holds, with what was given up on for good (see `TyCheck::class_attr_unknown`).
  attrs: crate::hash::IndexMap<String, Ty>,
  attrs_given_up: u32,
}

/// Gives up on what `attrs` holds under `name`, as `TyCheck::class_attr_unknown` does.
fn give_up_attr(attrs: &mut crate::hash::IndexMap<String, Ty>, name: &str) {
  match attrs.get_mut(name) {
    Some(existing) => *existing = Ty::External,
    None => {
      attrs.insert(name.to_string(), Ty::union([Ty::External, Ty::Absent]));
    }
  }
}

/// Enough of a class's [`ClassFacts`] to tell whether something has been done to it since:
/// what is done is never undone, but by putting back.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct ClassMark {
  flags: u8,
  volatile: usize,
  impure_writes: usize,
  attr_why: usize,
  why: bool,
  attrs_given_up: u32,
}

impl ClassMark {
  fn of(class: &super::ClassInfo) -> Self {
    ClassMark {
      flags: u8::from(class.opaque)
        | u8::from(class.replaced) << 1
        | u8::from(class.handed_on) << 2
        | u8::from(class.changed_in_project) << 3
        | u8::from(class.set_by_name) << 4,
      volatile: class.volatile.len(),
      impure_writes: class.impure_writes.len(),
      attr_why: class.attr_why.len(),
      why: class.why.is_some(),
      attrs_given_up: class.attrs_given_up,
    }
  }
}

impl ClassFacts {
  fn of(class: &super::ClassInfo) -> Self {
    ClassFacts {
      opaque: class.opaque,
      replaced: class.replaced,
      handed_on: class.handed_on,
      changed_in_project: class.changed_in_project,
      set_by_name: class.set_by_name,
      volatile: class.volatile.clone(),
      impure_writes: class.impure_writes.clone(),
      why: class.why.clone(),
      attr_why: class.attr_why.clone(),
      attrs: (*class.attrs).clone(),
      attrs_given_up: class.attrs_given_up,
    }
  }

  fn mark(&self) -> ClassMark {
    ClassMark {
      flags: u8::from(self.opaque)
        | u8::from(self.replaced) << 1
        | u8::from(self.handed_on) << 2
        | u8::from(self.changed_in_project) << 3
        | u8::from(self.set_by_name) << 4,
      volatile: self.volatile.len(),
      impure_writes: self.impure_writes.len(),
      attr_why: self.attr_why.len(),
      why: self.why.is_some(),
      attrs_given_up: self.attrs_given_up,
    }
  }

  /// Puts the class back as these say. Whether that changed it.
  fn restore(&self, class: &mut super::ClassInfo) -> bool {
    if ClassMark::of(class) == self.mark() {
      return false;
    }
    class.opaque = self.opaque;
    class.replaced = self.replaced;
    class.handed_on = self.handed_on;
    class.changed_in_project = self.changed_in_project;
    class.set_by_name = self.set_by_name;
    class.volatile = self.volatile.clone();
    class.impure_writes = self.impure_writes.clone();
    class.why = self.why.clone();
    class.attr_why = self.attr_why.clone();
    class.attrs = self.attrs.clone().into();
    class.attrs_given_up = self.attrs_given_up;
    class.patches += 1;
    true
  }

  /// What was done in this and not in `other`, as far as doing it again goes (see
  /// [`ClassFacts::apply`]); `None` for nothing.
  fn minus(&self, other: &ClassFacts) -> Option<ClassFacts> {
    let rest = ClassFacts {
      opaque: self.opaque && !other.opaque,
      replaced: self.replaced && !other.replaced,
      handed_on: self.handed_on && !other.handed_on,
      changed_in_project: self.changed_in_project && !other.changed_in_project,
      set_by_name: self.set_by_name && !other.set_by_name,
      volatile: self
        .volatile
        .iter()
        .filter(|name| !other.volatile.contains(name))
        .cloned()
        .collect(),
      impure_writes: self
        .impure_writes
        .iter()
        .filter(|name| !other.impure_writes.contains(name))
        .cloned()
        .collect(),
      why: self.why.clone(),
      attr_why: self.attr_why.clone(),
      attrs: self
        .attrs
        .iter()
        .filter(|(name, value)| value.says_nothing() && !other.attrs.get(*name).is_some_and(Ty::says_nothing))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect(),
      attrs_given_up: 0,
    };
    let nothing = !(rest.opaque || rest.replaced || rest.handed_on || rest.changed_in_project || rest.set_by_name)
      && rest.volatile.is_empty()
      && rest.impure_writes.is_empty()
      && rest.attrs.is_empty();
    (!nothing).then_some(rest)
  }

  /// What was done in either.
  fn merge(&mut self, other: &ClassFacts) {
    self.opaque |= other.opaque;
    self.replaced |= other.replaced;
    self.handed_on |= other.handed_on;
    self.changed_in_project |= other.changed_in_project;
    self.set_by_name |= other.set_by_name;
    for name in &other.volatile {
      if !self.volatile.contains(name) {
        self.volatile.push(name.clone());
      }
    }
    for name in &other.impure_writes {
      if !self.impure_writes.contains(name) {
        self.impure_writes.push(name.clone());
      }
    }
    if self.why.is_none() {
      self.why = other.why.clone();
    }
    for (name, why) in &other.attr_why {
      self.attr_why.entry(name.clone()).or_insert_with(|| why.clone());
    }
    for (name, value) in &other.attrs {
      if value.says_nothing() {
        give_up_attr(&mut self.attrs, name);
      }
    }
    self.attrs_given_up = self.attrs_given_up.max(other.attrs_given_up);
  }

  /// Does to the class what these say was done to it, as well as what was. Whether that
  /// changed it.
  fn apply(&self, class: &mut super::ClassInfo) -> bool {
    let before = ClassMark::of(class);
    class.opaque |= self.opaque;
    class.replaced |= self.replaced;
    class.handed_on |= self.handed_on;
    class.changed_in_project |= self.changed_in_project;
    class.set_by_name |= self.set_by_name;
    for name in &self.volatile {
      if !class.volatile.contains(name) {
        class.volatile.push(name.clone());
      }
    }
    for name in &self.impure_writes {
      if !class.impure_writes.contains(name) {
        class.impure_writes.push(name.clone());
      }
    }
    if class.why.is_none() {
      class.why = self.why.clone();
    }
    for (name, why) in &self.attr_why {
      class.attr_why.entry(name.clone()).or_insert_with(|| why.clone());
    }
    for (name, value) in &self.attrs {
      if value.says_nothing() && class.attrs.get(name).is_none_or(|now| !now.says_nothing()) {
        give_up_attr(&mut class.attrs, name);
        class.attrs_given_up += 1;
      }
    }
    let changed = ClassMark::of(class) != before;
    if changed {
      class.patches += 1;
    }
    changed
  }
}

impl TyCheck<'_> {
  /// A program starts as a process of its own does (9.1): nothing that ran in another has
  /// handed a function of the project to code not followed, renamed it or the like, nor done
  /// anything to a class that its module's body did not, nor assigned any name on a class. What the modules it imports again did as they ran is done again where it imports
  /// them (see `TyCheck::import_again`).
  fn begin_program(&mut self) {
    for function in &mut self.functions {
      FunctionHandled::default().restore(function);
    }
    // A class is as its module's body left it.
    for (id, base) in self.programs.class_base.iter().enumerate() {
      if let Some(base) = base {
        base.restore(&mut self.classes[id]);
      }
    }
    self.assigned.so_far.clear();
    self.imports.carried_reads.clear();
    self.remembering.function_epoch += 1;
    self.remembering.world_epoch += 1;
    self.assigned.generation += 1;
  }

  /// The program has run: what it did is kept for what runs once every program has. What it
  /// did that is not followed.
  fn end_program(&mut self) -> RunDid {
    let mut did = RunDid::default();
    for (id, function) in self.functions.iter().enumerate() {
      let handled = FunctionHandled::of(function);
      if handled != FunctionHandled::default() {
        let by_programs = self.programs.functions.entry(id).or_default();
        *by_programs = by_programs.or(handled);
        did.functions.push((id, handled));
      }
    }
    for (id, class) in self.classes.iter().enumerate() {
      let base = self.programs.class_base.get(id).and_then(Option::as_ref);
      if base.is_none_or(|base| base.mark() != ClassMark::of(class)) {
        let facts = ClassFacts::of(class);
        match self.programs.classes.get_mut(&id) {
          Some(by_programs) => by_programs.merge(&facts),
          None => {
            self.programs.classes.insert(id, facts.clone());
          }
        }
        did.classes.push((id, facts));
      }
    }
    self.programs.assigned.extend(self.assigned.so_far.iter().cloned());
    did.assigned = self.assigned.so_far.iter().cloned().collect();
    did
  }

  /// Every program has run: what is checked from here on has what any of them did.
  fn after_programs(&mut self) {
    for (id, handled) in std::mem::take(&mut self.programs.functions) {
      let function = &mut self.functions[id];
      FunctionHandled::of(function).or(handled).restore(function);
    }
    for (id, facts) in std::mem::take(&mut self.programs.classes) {
      facts.apply(&mut self.classes[id]);
    }
    let assigned = std::mem::take(&mut self.programs.assigned);
    self.assigned.so_far.extend(assigned);
    // So may a closure's variables.
    for activation in std::mem::take(&mut self.programs.closures) {
      self.scope.forget_closed(activation);
    }
    // A module's variable some program left otherwise than its body did may hold either.
    for ((module, name), ()) in std::mem::take(&mut self.programs.module_writes) {
      if self.scope.module_variable(module, &name).is_some() {
        self.scope.set_module_variable(module, &name, Ty::External);
      }
    }
    self.remembering.function_epoch += 1;
    self.remembering.world_epoch += 1;
    self.assigned.generation += 1;
  }

  /// What lasts of this program's run so far: see [`RunFacts`].
  fn run_facts(&self) -> RunFacts {
    RunFacts {
      functions: self.functions.iter().map(FunctionHandled::of).collect(),
      classes: self.classes.iter().map(ClassMark::of).collect(),
      assigned: self.assigned.so_far.clone(),
    }
  }

  /// What was done since `before`: the functions and classes something was done to, with what
  /// had been done to them by now, and the names made assignable. A class made since is as its
  /// module's body left it, wherever that module runs: what was done to it since then is
  /// kept.
  fn run_facts_since(&self, before: &RunFacts) -> RunDid {
    let mut functions = Vec::new();
    for (id, function) in self.functions.iter().enumerate() {
      let handled = FunctionHandled::of(function);
      if handled != before.functions.get(id).copied().unwrap_or_default() {
        functions.push((id, handled));
      }
    }
    let mut classes = Vec::new();
    for (id, class) in self.classes.iter().enumerate() {
      let then = match before.classes.get(id) {
        Some(mark) => Some(*mark),
        None => self.programs.class_base.get(id).and_then(Option::as_ref).map(ClassFacts::mark),
      };
      if then.is_some_and(|then| then != ClassMark::of(class)) {
        classes.push((id, ClassFacts::of(class)));
      }
    }
    let assigned = self
      .assigned
      .so_far
      .iter()
      .filter(|name| !before.assigned.contains(*name))
      .cloned()
      .collect();
    RunDid { functions, classes, assigned }
  }
}

/// Where `from ... import` at the top level of a module whose statements are `body`, or in an
/// `if` or `try` there, imports what it binds to `name`: the level of the import, the module it
/// names, and the name imported.
fn imported_from(body: &[hir::Stmt], name: &str) -> Option<(u32, Option<String>, String)> {
  for stmt in body {
    let found = match stmt {
      hir::Stmt::ImportFrom { level, module, names } => names.iter().find_map(|ImportAlias { name: imported, asname }| {
        (asname.as_ref().unwrap_or(imported) == name).then(|| (*level, module.clone(), imported.clone()))
      }),
      hir::Stmt::If { body, orelse, .. } => imported_from(body, name).or_else(|| imported_from(orelse, name)),
      hir::Stmt::Try { body, handlers, orelse, finalbody, .. } => imported_from(body, name)
        .or_else(|| handlers.iter().find_map(|handler| imported_from(&handler.body, name)))
        .or_else(|| imported_from(orelse, name))
        .or_else(|| imported_from(finalbody, name)),
      _ => None,
    };
    if found.is_some() {
      return found;
    }
  }
  None
}
