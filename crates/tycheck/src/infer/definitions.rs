//! Function definitions: what a `def` makes (8.7), and its body gone through apart from any call,
//! with what its parameters may be not known, or as its annotations declare them.

use super::*;

impl<'m> TyCheck<'m> {
  /// Infers a function body in a fresh frame, returning what its paths did and the state of its
  /// frame on return (joined over every `return`).
  pub(super) fn infer_body(&mut self, def: &'m FunctionDef, mut ctx: FnCtx, mut frame: Frame) -> (FnCtx, Frame) {
    ctx.began_at = self.depth();
    let activation = self.activation_for(def);
    frame.activation = activation;
    self.fn_stack.push(ctx);
    // What the body gives up on was reached through the expression that runs it.
    let sites = crate::heap::enter_call_site();
    self.scope.push(frame);
    // Loops of the caller are not ours to `break` out of, nor are its `finally` blocks run by
    // a `return` here.
    self.with(|this| &mut this.ways_out, Default::default(), |this| {
      if this.infer_block(&def.body) == Flow::Next {
        // Falling off the end returns `None`.
        this.record_return(Ty::None);
      }
    });
    let mut ctx = self.fn_stack.pop().unwrap();
    crate::heap::leave_call_site(sites);
    // What the call leaves behind is what its returning paths did, joined. No path returns
    // only when every path raises.
    if let Some(exit) = ctx.exit_state.take() {
      self.scope = exit;
    }
    // What it returns may be a different object on each path.
    if let Some(ret) = &mut ctx.ret {
      self.scope.heap.compact(ret);
    }
    let frame = self.scope.pop();
    // This run is over; the functions it defined keep the frames they closed over, and share
    // them, so what one changes the others see.
    if !ctx.defined.is_empty() && self.may_reach_defined(activation, &ctx) {
      let rebound: Vec<String> = ctx
        .defined
        .iter()
        .flat_map(|&id| self.def(id).rebinds.iter().cloned())
        .collect();
      self.scope.close_over(activation, frame.clone(), &rebound);
    }
    (ctx, frame)
  }

  /// What `__name__` holds in the module whose code runs now: what a class made now gets as
  /// its `__module__`.
  pub(super) fn dunder_name_here(&self) -> Ty {
    self
      .scope
      .module_variable(self.current, "__name__")
      .cloned()
      .unwrap_or(Ty::Str(None))
  }

  /// The activation for a run of `def` starting now: a new one, unless a pass through a loop
  /// started the same run before; see [`Loops::pass_activations`].
  pub(super) fn activation_for(&mut self, def: &FunctionDef) -> u32 {
    let activation = self.new_activation(def);
    self
      .defined
      .activation_writes
      .entry(activation)
      .or_insert_with(crate::heap::next_write);
    if !self.undo.activation_marks.is_empty() {
      self.undo.activations.push(activation);
    }
    activation
  }

  /// See [`TyCheck::activation_for`].
  pub(super) fn new_activation(&mut self, def: &FunctionDef) -> u32 {
    let site = std::ptr::from_ref(def) as usize;
    let Some(runs) = self.loops.runs.last_mut() else {
      self.next_activation += 1;
      return self.next_activation - 1;
    };
    let count = runs.started.entry(site).or_insert(0);
    let key = (runs.loop_id, runs.owner, site, *count);
    *count += 1;
    let next = &mut self.next_activation;
    *self.loops.pass_activations.entry(key).or_insert_with(|| {
      *next += 1;
      *next - 1
    })
  }

  /// Whether anything may still reach a function the run with this activation defined, now
  /// that it is over: only then is its frame kept for them. One reached by nothing can never
  /// be called; keeping its frame would only make each run differ from the last, so that a
  /// loop calling the function would never settle.
  pub(super) fn may_reach_defined(&self, activation: u32, ctx: &FnCtx) -> bool {
    // Handed to code that is not followed, or held by a class it defined.
    if ctx.defined.iter().any(|&id| {
      let info = &self.functions[id];
      info.released || info.class.is_some()
    }) || self.scope.has_closed_within(activation)
    {
      return true;
    }
    // Where they are most often found first, and the store last: it is the most to go through.
    let defined = |id: crate::ty::FuncId| ctx.defined.contains(&id);
    if ctx.ret.as_ref().is_some_and(|ret| ret.any_function(&defined))
      || ctx.yields.as_ref().is_some_and(|yields| yields.any_function(&defined))
      || self.scope.holds_function(&defined)
      || self.classes_hold_any(&ctx.defined)
    {
      return true;
    }
    // And what classes were given on this path under names not known, which only the class
    // holds.
    if self.given_unseen.by_name_seen.iter().any(|class| {
      self
        .scope
        .class_attr(*class, GIVEN_BY_NAME)
        .is_some_and(|given| given.any_function(&defined))
    }) {
      return true;
    }
    // In the store, only what was written since the run first started may hold them: the
    // functions did not exist before.
    let since = self.defined.activation_writes.get(&activation).copied().unwrap_or(0);
    self.scope.heap.holds_function_since(since, &defined)
  }

  /// Whether the attributes of any class hold one of functions `ids`.
  pub(super) fn classes_hold_any(&self, ids: &[usize]) -> bool {
    let mut held = self.held_by_classes.borrow_mut();
    held.update(self.classes.iter().map(|class| &class.attrs));
    let holds = ids.iter().any(|id| held.holds(*id));
    debug_assert_eq!(
      holds,
      self.classes.iter().any(|class| {
        class
          .attrs
          .values()
          .any(|ty| ty.any_function(&|id| ids.contains(&id)))
      }),
      "what is kept of the functions classes hold is what they hold"
    );
    holds
  }

  /// Evaluates the default values of `params`, from left to right, as a `def` does when it runs
  /// (8.7): what each gives, by position. The function keeps them (see
  /// [`TyCheck::keep_defaults`]).
  pub(super) fn evaluate_defaults(&mut self, params: &'m [hir::Param]) -> Vec<Option<Ty>> {
    params
      .iter()
      .map(|param| {
        let default = param.default?;
        Some(self.infer_expr(default))
      })
      .collect()
  }

  /// What function `function` (or the one a method bound to it holds) keeps as its defaults is
  /// read as `__defaults__` or `__kwdefaults__`, a tuple or dict not followed: what they hold
  /// is held there.
  pub(super) fn defaults_read(&mut self, function: &Ty) {
    let mut functions = Vec::new();
    self.load(function).functions(&mut functions);
    for id in functions {
      let defaults: Vec<Ty> = self.functions[id].defaults.iter().flatten().cloned().collect();
      for value in &defaults {
        self.forget_held(value);
      }
    }
  }

  /// Keeps `defaults`, what the `def` of `function` gave its parameters when it ran, for the
  /// calls that do not pass them: joined with what earlier runs gave, objects of the store
  /// among them, which the function holds, and which are given up with it when it is handed to
  /// code not followed (see [`TyCheck::release_function`]). Nothing is kept while a definition
  /// is checked, which runs nothing; nor for what is not a function of the project's: there,
  /// what they hold is held where it is not followed.
  pub(super) fn keep_defaults(&mut self, function: &Ty, defaults: Vec<Option<Ty>>) {
    let Ty::Function { id, .. } = function else {
      for value in defaults.iter().flatten() {
        self.forget_held(value);
      }
      return;
    };
    if self.scope.is_forgetting() {
      for value in defaults.iter().flatten() {
        self.forget_held(value);
      }
      return;
    }
    let released = self.functions[*id].released;
    if released {
      for value in defaults.iter().flatten() {
        self.escape(value);
      }
    }
    let kept = &mut self.functions[*id].defaults;
    if kept.len() < defaults.len() {
      kept.resize(defaults.len(), None);
    }
    for (index, value) in defaults.into_iter().enumerate() {
      let Some(value) = value else {
        continue;
      };
      kept[index] = Some(match kept[index].take() {
        Some(earlier) => earlier.join(&value),
        None => value,
      });
    }
  }

  /// Naming and binding (4.2.2): a name a function around `def` binds is that function's variable,
  /// also before it is assigned there, and not the module's of the same name nor a builtin. `frame`,
  /// about to run the body, holds each such name not assigned yet as something not known.
  pub(super) fn hold_enclosed(&self, def: &FunctionDef, frame: &mut Frame) {
    for name in &def.enclosed {
      if !def.rebinds.contains(name) && !self.scope.is_bound_in_a_function(name) {
        frame.vars.insert(name.as_str().into(), Ty::External);
      }
    }
  }

  /// Infers a definition on its own: parameters start unconstrained and pick up duck constraints
  /// from how the body uses them.
  pub(super) fn infer_function_def(&mut self, def: &'m FunctionDef) -> Ty {
    // A call in an annotation is made here, unless annotations are kept as text: either way
    // it may have been.
    for callee in &def.annotation_callees {
      let called = self.infer_expr(*callee);
      self.escape_expr(*callee, &called);
    }
    // A function defined here can set attributes on the parameters it closes over.
    for name in &def.free_names {
      self.note_mutated(name);
    }
    let id = self.register_function(def);
    let consulted_before = self.consulted.borrow().len();
    let functions_before = self.consulted_functions.borrow().len();
    if let Some(enclosing) = self.fn_stack.last_mut()
      && !enclosing.defined.contains(&id)
    {
      enclosing.defined.push(id);
    }

    let ctx = FnCtx {
      func: Some(id),
      params: def.params.iter().map(|param| param.name.clone()).collect(),
      ..FnCtx::default()
    };
    let mut frame = Frame::for_definition(def.params.iter().map(|param| param.name.as_str()));
    // `*args` and `**kwargs` are local names too; what they hold is up to the caller.
    for name in def.vararg.iter().chain(&def.kwarg) {
      frame.vars.insert(name.as_str().into(), Ty::External);
    }
    // The body does not run now. Infer it against a copy of the state, so nothing it does is
    // taken to have happened, and without the current values of the variables around it, which
    // may differ by the time it is called.
    let outer = self.scope.clone();
    { let kept = self.unchanged_here(); self.scope.forget_values(&self.rebound_after(def.name_span), &kept, &self.names.steady[self.current]); }
    self.bind_tables_bound_later();
    self.scope.handling_floor = self.raising.handling;
    // Nor are the classes and functions of the program changed by it.
    self.undo.marks.push(self.undo.log.len());
    self.undo.activation_marks.push(self.undo.activations.len());
    // When the body runs, the function's own name holds the function, unless a decorator puts
    // something else in its place or the name is bound again: a call of itself in its body
    // calls it.
    if !def.is_decorated && !self.rebound_after(def.name_span).contains(&def.name) {
      let itself = Ty::Function {
        id,
        params: def
          .params
          .iter()
          .map(|param| (param.name.clone(), Ty::External))
          .collect(),
        ret: Ty::External.into(),
        dict: None,
      };
      self.scope.define(&def.name, itself);
    }
    self.fresh_star_params(def, &mut frame);
    self.hold_enclosed(def, &mut frame);
    let before = self.scope.clone();
    let wrote_unknown = crate::heap::wrote_unknown_mark();
    let lost_before = self.loops.lost_track;
    // Once for each definition, not for one met in a call or in a pass that will be repeated; and
    // for one inside another that is gone through as it is declared, only then.
    let once = self.following.depth == 0 && self.quiet == 0 && self.speculating == 0;
    let declared = match once && !self.declared.later && !def.is_declaration && def.name != hir::LAMBDA {
      true => self.declared_params(def),
      false => Vec::new(),
    };
    let declared_later = self.declared.later;
    self.declared.later |= !declared.is_empty();
    let (mut ctx, gave_up) = self.run_definition(def, id, ctx, frame);
    self.declared.later = declared_later;
    let mut effects = self.scope.changed_names(&before);
    // A loop in the body that did not settle forgot every variable: not that the body
    // binds them. It can bind only what it declares `global` or `nonlocal` (what the functions
    // it calls bind is theirs, applied when they are run).
    if self.loops.lost_track != lost_before {
      effects.retain(|name| def.rebinds.contains(name));
    }
    self.functions[id].effects = effects;
    self.functions[id].stub_constrained = ctx.stub_constrained.clone();
    self.functions[id].uses = std::mem::take(&mut ctx.uses);
    self.functions[id].gone_through = ctx.gone_through.clone();
    self.functions[id].gone_again = ctx.gone_again.clone();
    self.functions[id].read_by_name = ctx.read_by_name.clone();
    if once {
      self.check_iterated_twice(def, &ctx.gone_again);
    }
    self.functions[id].mutates = def
      .params
      .iter()
      .map(|param| ctx.mutated.contains(&param.name))
      .collect();
    self.check_declared_return(def, &ctx);
    let mut relied_on: Vec<(usize, u32)> = self.consulted.borrow()[consulted_before..]
      .iter()
      .map(|class| (*class, self.classes[*class].patches))
      .collect();
    relied_on.sort_unstable();
    relied_on.dedup();
    self.functions[id].relied_on = relied_on;
    let mut relied_on_functions = self.consulted_functions.borrow()[functions_before..].to_vec();
    relied_on_functions.sort_unstable();
    relied_on_functions.dedup();
    self.functions[id].relied_on_functions = relied_on_functions;
    // What it returns and requires outlives the state the body was inferred in.
    if let Some(ret) = &mut ctx.ret {
      *ret = self.scope.heap.detach(ret);
    }
    if let Some(constraints) = &mut ctx.constraints {
      for constraint in constraints {
        *constraint = self.scope.heap.detach(constraint);
      }
    }
    self.scope = outer;
    // Nor did it write into anything: a module is not run again for what a body it defines
    // would write (see `TyCheck::knows_more_than_its_run`).
    crate::heap::forget_wrote_unknown_since(wrote_unknown);
    self.undo_definition();
    if once && !declared_later && !gave_up && !def.is_declaration && def.name != hir::LAMBDA {
      // Written at module level or in a class there, it is gone through once every module has
      // run: what its annotations name is there by then, and so is all its class is given, by the
      // classes that inherit from it too.
      if self.fn_stack.len() > 1 {
        if !declared.is_empty() {
          self.check_as_declared(def, id, declared);
        }
      } else if !self.declared.to_check.iter().any(|waiting| waiting.id == id) {
        self.declared.to_check.push(ToCheckAsDeclared {
          def,
          id,
          qualname: self.qualname.clone(),
        });
      }
    }
    if gave_up {
      // Too much work to finish: nothing is claimed about what it requires or returns.
      ctx.constraints = None;
      ctx.ret = None;
    }

    let mut constraints = ctx.constraints.clone().unwrap_or_default().into_iter();
    let params: Vec<(String, Ty)> = def
      .params
      .iter()
      .map(|param| {
        let constraint = constraints.next().unwrap_or(Ty::External);
        (param.name.clone(), constraint)
      })
      .collect();
    // Calling a generator or coroutine function does not give what its body returns: a
    // generator gives what the body yields, one at a time.
    // What calling a coroutine function gives is made where it is called (see
    // `TyCheck::make_coroutine`).
    if def.is_coroutine {
      self.functions[id].awaited_ret = (!ctx.saw_unsupported).then(|| ctx.return_ty());
    }
    let ret = match &ctx.yields {
      Some(yields) if def.is_generator && !ctx.saw_unsupported => {
        Ty::Iterator(Box::new(self.scope.heap.detach(yields)))
      }
      _ if def.is_deferred && !def.is_coroutine && !def.is_generator => {
        self.stub_object("types", "AsyncGeneratorType")
      }
      _ if def.is_deferred => Ty::External,
      _ => ctx.return_ty(),
    };

    // Record the definition-site view only: not re-evaluations for a call, nor passes that
    // will be repeated, nor the pass with parameters taken as declared (see
    // `TyCheck::check_as_declared`), whose view rests on the annotations.
    if self.following.depth == 0
      && self.quiet == 0
      && self.speculating == 0
      && !self.declared.now
      && def.name != hir::LAMBDA
    {
      self.record_signature(def, &params, &ret);
    }

    // Each run of the `def` makes a function of its own, with an empty `__dict__`. Only the
    // function holds it, and what reads it through `__dict__` or `vars()`: no other dict may be
    // it, so it is not among the dicts found by kind.
    let dict = match self.scope.heap.alloc_private(Ty::dict_of(ty::Entries::default())) {
      Ty::Ref(dict) => Some(ObjectRef {
        kind: ObjectKind::FunctionDict,
        id: dict.id,
      }),
      _ => None,
    };
    let made = Ty::Function {
      id,
      params: params.into(),
      ret: ret.into(),
      dict,
    };
    self.function_values.insert(id, made.clone());
    made
  }

  /// Adds the function a definition makes to those known, before anything is known of its body.
  fn register_function(&mut self, def: &'m FunctionDef) -> ty::FuncId {
    let home = self.scope.home_activation();
    let site = (std::ptr::from_ref(def) as usize, home);
    let id = *self.defined.functions.entry(site).or_insert(self.functions.len());
    let info = FuncInfo {
      def,
      module: self.current,
      home_is_module: (home as usize) < self.modules.len(),
      home,
      effects: Vec::new(),
      released: false,
      mutates: Vec::new(),
      active: 0,
      class: self
        .class_stack
        .last()
        .copied()
        .filter(|_| self.scope.in_class_body()),
      relied_on: Vec::new(),
      altered: false,
      renamed: false,
      defaults: Vec::new(),
      attrs_lost: false,
      cached: false,
      cached_results: Vec::new(),
      made_once: self.fn_stack.len() == 1 && self.scope.at_module_level() && self.ways_out.loop_exits.is_empty(),
      awaited_ret: None,
      relied_on_functions: Vec::new(),
      replaced: false,
      stub_constrained: HashSet::default(),
      uses: Vec::new(),
      gone_through: HashSet::default(),
      gone_again: HashSet::default(),
      read_by_name: Vec::new(),
      class_writes: Vec::new(),
      name_writes: Vec::new(),
    };
    match self.functions.get_mut(id) {
      // The same definition evaluated again in the same run, in a loop: what happened to the
      // function since still happened to it.
      Some(existing) => {
        *existing = FuncInfo {
          released: existing.released,
          active: existing.active,
          altered: existing.altered,
          renamed: existing.renamed,
          made_once: existing.made_once,
          defaults: existing.defaults.clone(),
          attrs_lost: existing.attrs_lost,
          cached: existing.cached,
          cached_results: existing.cached_results.clone(),
          replaced: existing.replaced,
          ..info
        };
      }
      None => self.functions.push(info),
    }
    id
  }

  /// Reports a parameter declared to take any iterable, an iterator included, that the body goes
  /// through more than once.
  fn check_iterated_twice(&mut self, def: &'m FunctionDef, gone_again: &HashSet<String>) {
    for param in &def.params {
      if gone_again.contains(&param.name)
        && param.annotation.as_ref().is_some_and(takes_any_iterable)
      {
        let message = format!(
          "`{}` is declared to take any iterable, an iterator included, but the body goes through it more than once: an iterator would give nothing the second time",
          param.name
        );
        self.report(Diagnostic::new(Rule::IteratedTwice, message, param.span));
      }
    }
  }

  /// Checks what the body returns against what the function is declared to return.
  fn check_declared_return(&mut self, def: &'m FunctionDef, ctx: &FnCtx) {
    let has_body = !def.is_deferred && !def.is_declaration && !ctx.saw_unsupported;
    if let (Some(annotation), Some(ret), true) = (&def.returns, &ctx.ret, has_body) {
      let declared = self.resolve(self.current, annotation);
      // Without a `return` anywhere, it is `None` only if the end of the body is reached,
      // which it is not when the last thing it does is call something that raises.
      let falls_off = !def.has_return && *ret == Ty::None;
      if !falls_off && self.fits_nowhere(ret, &declared) {
        let message = format!(
          "`{}` returns `{}`, but is declared to return `{annotation}`",
          def.name,
          self.show(ret)
        );
        self.report(Diagnostic::new(
          Rule::Annotation,
          message,
          def.name_span,
        ));
      }
    }
  }

  /// Keeps the definition-site view of a function, as it is shown.
  fn record_signature(&mut self, def: &'m FunctionDef, params: &[(String, Ty)], ret: &Ty) {
    let mut name = self.qualname.join(".");
    if !name.is_empty() {
      name.push('.');
    }
    name.push_str(&def.name);
    let signature = Signature {
      name,
      span: def.name_span,
      params: def
        .params
        .iter()
        .zip(params)
        .map(|(param, (_, constraint))| SignatureParam {
          name: param.name.clone(),
          constraint: constraint.clone(),
          annotation: param.annotation.as_ref().map(ToString::to_string),
          has_default: param.has_default,
          keyword_only: param.kind == ParamKind::KeywordOnly,
        })
        .collect(),
      vararg: def.vararg.clone(),
      kwarg: def.kwarg.clone(),
      ret: ret.clone(),
      returns: def.returns.as_ref().map(ToString::to_string),
    };
    // A definition reached on several paths (e.g. after a branch that returns) is one
    // function; keep its latest signature.
    let signatures = &mut self.signatures[self.current];
    match signatures.iter_mut().find(|s| s.span == def.name_span) {
      Some(existing) => *existing = signature,
      None => signatures.push(signature),
    }
  }

  /// Goes through the body of function `id`, defined by `def`, apart from any call of it, in
  /// `frame`, from the state there is: what its paths did, and whether its budget ran out.
  pub(super) fn run_definition(&mut self, def: &'m FunctionDef, id: usize, ctx: FnCtx, frame: Frame) -> (FnCtx, bool) {
    self.qualname.push(format!("{}.<locals>", def.name));
    // A definition met while evaluating a call is part of that call's work.
    let shared = self.following.depth > 0;
    // A definition is not a call: nothing in its body is reached by defining it, and what
    // fails in it is not caught by a `try` around the definition.
    let catching = std::mem::take(&mut self.raising.catching);
    let caught = self.raising.caught.take();
    // Each definition has its own allowance, but a file full of functions that each use
    // all of theirs (calling down through layers of others) would take the product. Once
    // the file's definitions have used a share of work together, the rest get little.
    // In a run made only to find what a module's import changes (see
    // `TyCheck::run_modules_not_run`), nothing found in a body is reported, and the body is
    // checked again where the module runs for real: each gets what is left once the share is
    // used.
    let spent = match self.declared.now {
      true => self.declared.work,
      false => self.budget.definition_work,
    };
    let allowance = if spent < FILE_DEFINITION_BUDGET && self.speculating == 0 {
      DEFINITION_BUDGET
    } else {
      SPENT_DEFINITION_BUDGET
    };
    let work_before = self.budget.work;
    // A method of a test class runs only when unittest runs it, which the checker follows once
    // the module is imported (`unittest.rs`), keeping the rest of the project as if it had not:
    // what its body would do to the project's classes and functions is not done by defining it.
    let marks = self.runs_after_import(id).then(|| self.test_marks());
    let apart = crate::heap::hold_apart();
    let run = |this: &mut Self| this.with_budget(allowance, shared, |this| this.infer_body(def, ctx, frame));
    // The body is not on the path the definition is written on.
    let run = |this: &mut Self| this.with(|this| &mut this.speculative, 0, run).0;
    let run = |this: &mut Self| this.with(|this| this.relied.held_unseen.get_mut(), false, run).0;
    // Defined while a call is followed: what fails in its body is the definition's, checked
    // where it is written, not the call's.
    let ((ctx, _), gave_up) = self.in_condition(|this| this.quietly_if(shared, run));
    crate::heap::hold_again(apart);
    if let Some(marks) = marks {
      self.put_back_marks(marks);
    }
    if !shared {
      match self.declared.now {
        true => self.declared.work += self.budget.work - work_before,
        false => self.budget.definition_work += self.budget.work - work_before,
      }
    }
    self.raising.catching = catching;
    self.raising.caught = caught;
    self.qualname.pop();
    (ctx, gave_up)
  }

  /// What `annotation`, that of `param`, a parameter of a function of `module`, declares. With
  /// `None` as its default (`x: T = None`) it may be `None` too, as PEP 484 first had it.
  pub(super) fn resolve_param(&self, module: usize, param: &hir::Param, annotation: &Annotation) -> Ty {
    let declared = self.resolve(module, annotation);
    let exprs = &self.modules[module].exprs;
    match param.default {
      Some(default) if matches!(exprs[default], Expr::None) && declared != Ty::External => {
        Ty::union([declared, Ty::None])
      }
      _ => declared,
    }
  }

  /// The parameters of `def` whose annotations say what they are, with what that is.
  pub(super) fn declared_params(&self, def: &'m FunctionDef) -> Vec<(&'m str, Ty)> {
    let declared = def.params.iter().filter_map(|param| {
      let ty = self.resolve_param(self.current, param, param.annotation.as_ref()?);
      Some((param.name.as_str(), usable(ty)?))
    });
    declared.collect()
  }

  /// Notes the methods each class has, for [`TyCheck::attributes_given`]: once every class is
  /// known.
  pub(super) fn note_methods(&mut self) {
    let mut methods_of: HashMap<usize, Vec<usize>> = HashMap::default();
    for (id, info) in self.functions.iter().enumerate() {
      if let Some(class) = info.class {
        methods_of.entry(class).or_default().push(id);
      }
    }
    self.declared.methods_of = Some(methods_of);
    let methods = self.functions.iter().filter_map(|info| Some((info, self.classes[info.class?].name.as_str())));
    let stored = methods.flat_map(|(info, class)| {
      let stores = info.def.on_first.stores.iter();
      stores.map(move |attr| mangled(class, attr).into_owned())
    });
    self.declared.set_on_first = stored.collect();
  }

  /// Goes through a function as it is declared, if its parameters are annotated, or it is a method
  /// that reads an attribute its class is declared to have. In a method, the first parameter is
  /// an object of the class.
  /// Whether it was gone through only to explain what it reveals (`--why`): a method that reads
  /// nothing of its object known to be declared, where what it finds is otherwise not looked for.
  pub(super) fn check_function_as_declared(&mut self, function: ToCheckAsDeclared<'m>) -> bool {
    let ToCheckAsDeclared { def, id, qualname } = function;
    let mut declared = self.declared_params(def);
    let mut only_to_explain = false;
    if let Some((class, object)) = self.declared_self(def, id) {
      let attributes = self.attributes_declared(class);
      let reads = def.on_first.reads.iter();
      let name = self.classes[class].name.as_str();
      let mut reads = reads.map(|(read, _)| mangled(name, read));
      // What an undecorated method calls on its object is checked as it is (see
      // `TyCheck::check_self_calls`).
      // What its own methods and properties say they return is known only so.
      let calls = |read: &str| match self.class_attribute(class, read) {
        Some(found) => def.is_decorated || self.declares_returned(found),
        None => false,
      };
      // An object a class method makes of its class (3.2, "Class method objects") is one of the
      // class, or of a subclass: what is called on it is checked as declared.
      let makes = def.on_first.makes && self.body_given(def, self.functions[id].module) == Some(call::BodyGiven::Class);
      if !declared.is_empty()
        || makes
        || reads.any(|read| attributes.iter().any(|(attr, _)| *attr == *read) || calls(&read))
      {
        declared.push((def.params[0].name.as_str(), object));
      } else if crate::heap::explaining() {
        only_to_explain = true;
        declared.push((def.params[0].name.as_str(), object));
      }
    }
    if !declared.is_empty() {
      self.with(|this| &mut this.qualname, qualname, |this| this.check_as_declared(def, id, declared));
    }
    only_to_explain
  }

  /// Whether `found`, which a class has under some name, is a function, or a descriptor of one, that
  /// declares it returns something.
  pub(super) fn declares_returned(&self, found: &Ty) -> bool {
    match found {
      Ty::Descriptor(_, function) => self.declares_returned(function),
      Ty::Function { id, .. } => {
        let returns = &self.def(*id).returns;
        returns.as_ref().is_some_and(|returns| returns.to_string() != "None")
      }
      _ => false,
    }
  }

  /// What the first parameter of function `id`, defined by `def`, holds where it is a method: an
  /// object of its class, or the class. `None` for any other function, for one whose decorators do
  /// not say unless it names the parameter `self`, and where the parameter is annotated.
  pub(super) fn declared_self(&self, def: &FunctionDef, id: usize) -> Option<(usize, Ty)> {
    let class = self.functions[id].class?;
    let first = def.params.first()?;
    let info = &self.classes[class];
    if first.annotation.is_some() || first.kind == ParamKind::KeywordOnly || info.metatype {
      return None;
    }
    let itself = Ty::Class {
      id: class,
      name: info.name.clone().into(),
    };
    let given = match self.body_given(def, self.functions[id].module) {
      _ if IMPLICIT_CLASS_METHODS.contains(&def.name.as_str()) => call::BodyGiven::Class,
      None if first.name == "self" => call::BodyGiven::Object,
      given => given?,
    };
    match given {
      call::BodyGiven::Object => Some((class, self.object_declared_of(&itself))),
      call::BodyGiven::Class => Some((class, itself)),
      call::BodyGiven::Nothing => None,
    }
  }

  /// What objects of `class` are declared to have: what the class, or one it inherits from, says
  /// in so many words (`name: T`, `self.name: T`), and, where a body is gone through as it is
  /// declared, what its methods only give what an annotated parameter was given
  /// (`self.name = name`).
  pub(super) fn attributes_declared(&self, class: usize) -> std::rc::Rc<Vec<(String, Ty)>> {
    let found = self.attributes_declared_now(class);
    if let Some(seen) = self.declared.seen.borrow_mut().as_mut()
      && !seen.iter().any(|(known, _)| *known == class)
    {
      seen.push((class, found.clone()));
    }
    found
  }

  /// [`AsDeclared::attributes`], as it is now.
  pub(super) fn attributes_declared_now(&self, class: usize) -> std::rc::Rc<Vec<(String, Ty)>> {
    if let Some(known) = self.declared.attributes.borrow().get(&class) {
      return known.clone();
    }
    let mut found: IndexMap<String, Ty> = IndexMap::default();
    for base in self.classes[class].mro.iter().rev() {
      for (attr, (module, annotation)) in &self.classes[*base].declared {
        let declared = self.resolve(*module, annotation);
        // The class holds a descriptor under the name: an instance has what its `__get__` gives,
        // which is found where it is read, if the class was seen to be given one.
        let descriptor = self.classes[*base].declared_in_body.contains(attr) && self.answers_reads(&declared);
        found.insert(attr.clone(), if descriptor { Ty::External } else { declared });
      }
    }
    if self.declared.methods_of.is_some() {
      for (attr, (ty, made)) in self.attributes_given(class) {
        if !found.contains_key(&attr) && made {
          self.declared.attributes_made.borrow_mut().insert((class, attr.clone()));
        }
        found.entry(attr).or_insert(ty);
      }
    }
    found.retain(|_, ty| *ty != Ty::External);
    let found = std::rc::Rc::new(found.into_iter().collect::<Vec<_>>());
    // Outside such a pass, more may be declared before it is asked again.
    if self.declared.methods_of.is_some() {
      self.declared.attributes.borrow_mut().insert(class, found.clone());
    }
    found
  }

  /// The attributes that methods give objects of `class`, with what their assignments give, each of
  /// them known: what an annotated parameter is declared to be, or what is worked out, and whether
  /// any is. Not one that is set in any other way, by a method of a class
  /// the object may also be of or on anything but `self`, or that a class body binds.
  pub(super) fn attributes_given(&self, class: usize) -> IndexMap<String, (Ty, bool)> {
    self.attributes_given_why(class, false).0
  }

  /// [`TyCheck::attributes_given`], and, with `explain`, why each attribute a method sets on its
  /// object is not among them, or why none is: where, if at one place, and what.
  pub(super) fn attributes_given_why(&self, class: usize, explain: bool) -> AttributesGiven {
    let mut found: IndexMap<String, Vec<Ty>> = IndexMap::default();
    let mut why: HashMap<String, NotGiven> = HashMap::default();
    let Some(methods_of) = &self.declared.methods_of else {
      return (IndexMap::default(), why, None);
    };
    let family: HashSet<usize> = (0..self.classes.len())
      .filter(|other| self.classes[*other].mro.contains(&class))
      .flat_map(|other| self.classes[other].mro.iter().copied())
      .collect();
    let methods = || family.iter().filter_map(|class| methods_of.get(class)).flatten();
    if methods().all(|id| self.functions[*id].def.on_first.sites.is_empty()) {
      let none = explain.then(|| NotGiven {
        at: None,
        what: format!(
          "no method of `{}`, of a class it inherits from or of one that inherits from it sets \
           anything on its object",
          self.classes[class].name
        ),
      });
      return (IndexMap::default(), why, none);
    }
    // Where `self.attr = ...` is written in method `info`.
    let site = |info: &FuncInfo, at: TextSize| {
      let len = info.def.params.first().map_or(0, |first| first.name.len());
      (info.module, TextRange::at(at, TextSize::from(len as u32)))
    };
    let mut note = |attr: String, at: Option<(usize, TextRange)>, what: &dyn Fn() -> String| {
      if explain {
        why.entry(attr).or_insert_with(|| NotGiven { at, what: what() });
      }
    };
    let mut otherwise: HashSet<String> = HashSet::default();
    let mut updated: HashSet<String> = HashSet::default();
    let mut made: HashSet<String> = HashSet::default();
    for id in methods() {
      let info = &self.functions[*id];
      let on_first = &info.def.on_first;
      let stored = |attr: &str| {
        let class = info.class.map_or("", |class| self.classes[class].name.as_str());
        mangled(class, attr).into_owned()
      };
      if on_first.dynamic {
        let dynamic = explain.then(|| NotGiven {
          at: Some((info.module, info.def.name_span)),
          what: format!(
            "`{}` sets attributes on its object under names that are not known (`setattr`, or \
             through `__dict__`), so what any of them holds is not known",
            info.def.name
          ),
        });
        return (IndexMap::default(), HashMap::default(), dynamic);
      }
      // Set with `setattr`, or on another name for the object.
      for attr in &on_first.stores {
        let times = |names: &mut dyn Iterator<Item = &String>| names.filter(|name| *name == attr).count();
        if times(&mut on_first.sites.iter().map(|(attr, _)| attr)) != times(&mut on_first.stores.iter()) {
          otherwise.insert(stored(attr));
          note(stored(attr), Some((info.module, info.def.name_span)), &|| {
            format!("`{}` sets `{attr}` other than as `self.{attr} = ...`, with `setattr` or on another name", info.def.name)
          });
        }
      }
      for (attr, at) in &on_first.sites {
        let written = on_first.given.iter().find(|(given, _)| given == at).map(|(_, given)| given);
        let worked_out = || {
          let at = (info.module, *at);
          let first = self.declared.attributes_assigned.get(&at).cloned().flatten();
          first.or_else(|| self.declared.attributes_assigned_declared.get(&at).cloned().flatten())
        };
        let given = match written {
          Some(hir::Given::None) => Some(Ty::None),
          Some(hir::Given::Updated) => {
            updated.insert(stored(attr));
            note(stored(attr), Some(site(info, *at)), &|| {
              format!("`{attr}` is changed by an operator here, and what that gives is not worked out unless it only ever holds collections")
            });
            continue;
          }
          Some(hir::Given::Param(name, not_none)) => {
            let param = info.def.params.iter().find(|given| given.name == *name);
            let declared = param.and_then(|param| usable(self.resolve_param(info.module, param, param.annotation.as_ref()?)));
            // Set where a test has ruled out `None`: what is left.
            declared.map(|declared| match not_none {
              true => declared.without_none(),
              false => declared,
            })
          }
          _ => {
            made.insert(stored(attr));
            worked_out().or_else(|| {
              let Some(hir::Given::Called(name)) = written else {
                return None;
              };
              // In a class made in a function, the name may be the function's.
              let in_module = info.class.is_some_and(|class| self.classes[class].made_once);
              in_module.then(|| self.made_by_calling(info.module, name)).flatten()
            })
          }
        };
        match given {
          Some(given) => found.entry(stored(attr)).or_default().push(given),
          None => {
            otherwise.insert(stored(attr));
            note(stored(attr), Some(site(info, *at)), &|| match written {
              Some(hir::Given::Param(name, _)) => format!(
                "`{attr}` is given `{name}` here, which is not annotated, or is declared as something that says nothing of what it has"
              ),
              _ => format!(
                "`{attr}` is given something here that is not known, either when `{}` is gone through on its own or with its parameters holding what they are declared to be",
                info.def.name
              ),
            });
          }
        }
      }
    }
    let mut given = IndexMap::default();
    for (attr, each_given) in found {
      if otherwise.contains(&attr) {
        continue;
      }
      if let Some(elsewhere) = self.where_set_elsewhere(as_written(&attr), class) {
        note(attr.clone(), elsewhere.0, &|| elsewhere.1.clone());
        continue;
      }
      if self.assigned.on_self_outside_methods.contains(as_written(&attr)) {
        note(attr.clone(), None, &|| {
          format!("`{attr}` is set on `self` somewhere other than in a method, where `self` may be any object")
        });
        continue;
      }
      if let Some(binds) = family.iter().find(|class| self.classes[**class].attrs.contains_key(&attr)) {
        let binds = &self.classes[*binds].name;
        note(attr.clone(), None, &|| format!("the body of class `{binds}` binds `{attr}` too"));
        continue;
      }
      let mut each: Vec<Ty> = Vec::new();
      for ty in each_given {
        let members = match ty {
          Ty::Union(members) => members.into_vec(),
          ty => vec![ty],
        };
        for ty in members {
          if !each.contains(&ty) {
            each.push(ty);
          }
        }
      }
      // Changed in place by an operator, a collection is what it was (6.12); what anything else
      // gives is not worked out. And there is more to come of one that is only ever `None`.
      let known = match updated.contains(&attr) {
        true => each.iter().all(Ty::is_collection),
        false => each.iter().any(|ty| *ty != Ty::None),
      };
      if !known {
        if !updated.contains(&attr) {
          note(attr.clone(), None, &|| format!("`{attr}` is only ever given `None` by the methods"));
        }
        continue;
      }
      let ty = match each.len() {
        1 => each.remove(0),
        _ => Ty::Union(each.into()),
      };
      let made = made.contains(&attr);
      given.insert(attr, (ty, made));
    }
    if explain {
      for attr in given.keys() {
        why.remove(attr);
      }
    }
    (given, why, None)
  }

  /// Keeps what `object.attr = value` gives an attribute of the object a method is called on, as its
  /// body is gone through apart from any call (see [`TyCheck::attributes_given`]).
  pub(super) fn note_attribute_assigned(&mut self, object: ExprId, value: &Ty) {
    if self.following.depth > 0 || !self.is_own_object(object) {
      return;
    }
    let held = self.held_whenever(value);
    let at = (self.current, self.module.span(object).start());
    if self.declared.now {
      self.declared.writes.push(at);
    }
    let replacing = self.declared.now && self.declared.replacing.remove(&at);
    let assigned = match self.declared.now {
      true => &mut self.declared.attributes_assigned_declared,
      false => &mut self.declared.attributes_assigned,
    };
    let before = assigned.get(&at).cloned();
    if replacing {
      assigned.remove(&at);
    }
    let known = assigned.entry(at).or_insert_with(|| held.clone());
    *known = known.take().zip(held).map(|(known, held)| match known == held {
      true => known,
      false => Ty::union([known, held]),
    });
    // What objects of the class are declared to have may be more now.
    if self.declared.now && before.as_ref() != Some(known) {
      self.declared.attributes.borrow_mut().clear();
    }
  }

  /// Keeps what the object of `object.attr = value` may be, where it is not the object a method
  /// is called on, as the body is gone through apart from any call (see
  /// [`TyCheck::where_set_elsewhere`]).
  pub(super) fn note_stored_on(&mut self, object: ExprId, value: &Ty) {
    if self.following.depth > 0 || self.is_own_object(object) {
      return;
    }
    let classes = self.classes_stored_on(value);
    let at = (self.current, self.module.span(object).start());
    if self.declared.now {
      self.declared.writes.push(at);
    }
    let replacing = self.declared.now && self.declared.replacing.remove(&at);
    let stored = match self.declared.now {
      true => &mut self.declared.stored_on_declared,
      false => &mut self.declared.stored_on,
    };
    let before = stored.get(&at).cloned();
    if replacing {
      stored.remove(&at);
    }
    let known = stored.entry(at).or_insert_with(|| classes.clone());
    *known = known.take().zip(classes).map(|(mut known, classes)| {
      for class in classes {
        if !known.contains(&class) {
          known.push(class);
        }
      }
      known
    });
    if before.as_ref() != Some(known) {
      self.declared.attributes.borrow_mut().clear();
    }
  }

  /// The classes of the project `value` may be an object of, or be: what setting an attribute
  /// on it may change (3.3.2). None for a module, function or value of a builtin type, and
  /// `None` where it may be anything (not known, or of a class from outside the project, which a
  /// class of the project may inherit from).
  pub(super) fn classes_stored_on(&self, value: &Ty) -> Option<Vec<usize>> {
    match value {
      Ty::Union(members) => {
        let mut classes = Vec::new();
        for member in members.iter() {
          for class in self.classes_stored_on(member)? {
            if !classes.contains(&class) {
              classes.push(class);
            }
          }
        }
        Some(classes)
      }
      Ty::Class { id, .. } => Some(vec![*id]),
      Ty::Module(_) | Ty::Function { .. } | Ty::None => Some(Vec::new()),
      _ => match self.load(value) {
        Ty::Instance { class, .. } => Some(vec![class]),
        _ => None,
      },
    }
  }

  /// Where `attr` is set on something other than `self` that may be an object of `class`, or a
  /// class it inherits from: on an object of any class that `class` and the one it is set on are
  /// both among the bases of, by what the object is where that is known, by what it is declared
  /// to be where that is not, and anywhere else. The place, if it is known, and what is set on.
  pub(super) fn where_set_elsewhere(&self, attr: &str, class: usize) -> Option<(Option<(usize, TextRange)>, String)> {
    let stores = self.declared.stores_not_on_self.get(attr)?;
    stores.iter().find_map(|(module, at)| {
      let Some(at) = at else {
        return Some((None, format!("`{attr}` is set with `setattr` or deleted somewhere, on an object that is not known")));
      };
      let place = Some((*module, TextRange::empty(*at)));
      let key = (*module, *at);
      let first = self.declared.stored_on.get(&key).cloned().flatten();
      let Some(on) = first.or_else(|| self.declared.stored_on_declared.get(&key).cloned().flatten()) else {
        return Some((place, format!("`{attr}` is set here on an object that is not known, which may be any")));
      };
      let shared = on.iter().find(|on| {
        self
          .classes
          .iter()
          .any(|other| other.mro.contains(on) && other.mro.contains(&class))
      })?;
      let name = &self.classes[*shared].name;
      Some((place, format!("`{attr}` is set here on what may be an object of `{name}`")))
    })
  }

  /// What `value`, given to an attribute, still is whenever the attribute is read: an object of
  /// its class, a list of anything, any number. `None` where that says nothing.
  pub(super) fn held_whenever(&self, value: &Ty) -> Option<Ty> {
    let unknown = || Box::new(Ty::External);
    Some(match value.undeclared().0 {
      Ty::None => Ty::None,
      Ty::Bool(_) => Ty::Bool(None),
      Ty::Int(_) => Ty::Int(None),
      Ty::Float(_) => Ty::Float(None),
      Ty::Str(_) | Ty::StrAround(_) => Ty::Str(None),
      Ty::Tuple(items) => Ty::Tuple(items.iter().map(|item| self.held_whenever(item).unwrap_or(Ty::External)).collect()),
      Ty::TupleOf(_) => Ty::TupleOf(unknown()),
      Ty::StubInstance(stub, _) => Ty::StubInstance(stub.clone(), Vec::new()),
      Ty::Union(members) => {
        let members: Option<Vec<Ty>> = members.iter().map(|member| self.held_whenever(member)).collect();
        Ty::union(members?)
      }
      Ty::Ref(object) => match object.kind {
        ObjectKind::List => Ty::List(unknown(), None),
        ObjectKind::Set(kind) => Ty::Set(kind, unknown(), None),
        ObjectKind::Dict => match self.dict_class(value) {
          None => Ty::dict(Ty::External, Ty::External),
          Some(Some(Ty::Stub(stub))) => Ty::StubInstance(stub, Vec::new()),
          Some(_) => return None,
        },
        ObjectKind::Instance(class) => {
          let name = self.class_name(class);
          usable(self.object_declared_of(&Ty::Class {
            id: class,
            name: name.into(),
          }))?
        }
        _ => return None,
      },
      _ => return None,
    })
  }

  /// What calling `name`, as it is written in `module`, gives, where it is a class whose objects
  /// calling it makes: one of them. `None` for anything else, and for a collection, of which that
  /// does not say what it holds.
  pub(super) fn made_by_calling(&self, module: usize, name: &str) -> Option<Ty> {
    let first = name.split('.').next().unwrap_or_default();
    if self.modules[module].rebound_names.iter().any(|rebound| rebound == first) {
      return None;
    }
    let class = match self.named_holder(module, name) {
      Some(class) => class,
      None if self.modules[module].bound_names.contains(&name.to_string()) => return None,
      None => self.stdlib.value(self.stdlib.class_named("builtins", name)?),
    };
    if let Ty::Class { id, .. } = &class
      && self.classes[*id].construction_unknown
    {
      return None;
    }
    let object = usable(self.object_declared_of(&class))?;
    (!object.is_collection()).then_some(object)
  }

  /// What is said of what is found where what is declared was taken on trust.
  pub(super) fn declared_note(&self) -> &'static str {
    match self.declared.held_made.get() {
      _ if self.relied.held_unseen.get() => UNSEEN_NOTE,
      true => GIVEN_NOTE,
      false => ANNOTATION_NOTE,
    }
  }

  /// Goes through the body of function `id` once more, with each of the parameters in `declared`
  /// holding what its annotation says it is (PEP 484). The first time, they held nothing known, to find what the
  /// body requires of them: that proves a call wrong, whatever is declared. What this finds
  /// besides rests on the annotations, so it is kept apart (see
  /// [`TyCheck::add_found_as_declared`]) and nothing else is taken from it.
  pub(super) fn check_as_declared(&mut self, def: &'m FunctionDef, id: usize, declared: Vec<(&str, Ty)>) {
    let already = std::mem::replace(&mut self.declared.now, true);
    let held_made = self.declared.held_made.replace(false);
    let found = self.go_through_again(def, id, declared);
    self.declared.now = already;
    let note = self.declared_note();
    let found = found.into_iter().map(|finding| match finding.is_error() {
      true => finding.unproven_by_types(note),
      false => finding,
    });
    self.declared.found[self.current].extend(found);
    self.declared.held_made.set(held_made);
  }

  /// Goes through the body of function `id` as when it was defined, but now that the module has bound every
  /// name it binds, which is what the body finds when it runs (4.2.2): what is found so is proven as it
  /// would have been there. See [`TyCheck::late_suspects`].
  pub(super) fn check_with_names_bound(&mut self, function: ToCheckAsDeclared<'m>) {
    let ToCheckAsDeclared { def, id, qualname } = function;
    // It has an allowance of its own, whatever the definitions of the file used.
    let spent = std::mem::take(&mut self.budget.definition_work);
    let found = self.with(|this| &mut this.qualname, qualname, |this| this.go_through_again(def, id, Vec::new())).0;
    self.budget.definition_work = spent;
    let items = &mut self.diagnostics[self.current].items;
    for finding in found {
      // What it shows a value to be, it knows better now.
      if finding.rule == Rule::RevealType {
        items.retain(|item| item.rule != Rule::RevealType || item.span != finding.span);
      }
      if !items.contains(&finding) {
        items.push(finding);
      }
    }
  }

  /// Goes through the body of function `id` once more, with each of the parameters in `declared` holding
  /// that and the others nothing known, and leaves everything as it was: what is reported there.
  fn go_through_again(&mut self, def: &'m FunctionDef, id: usize, declared: Vec<(&str, Ty)>) -> Vec<Diagnostic> {
    let reported = self.diagnostics[self.current].items.len();
    let (self_calls, late_calls) = (self.self_calls.len(), self.late_calls.len());

    let outer = self.scope.clone();
    { let kept = self.unchanged_here(); self.scope.forget_values(&self.rebound_after(def.name_span), &kept, &self.names.steady[self.current]); }
    self.bind_tables_bound_later();
    self.scope.handling_floor = self.raising.handling;
    self.undo.marks.push(self.undo.log.len());
    self.undo.activation_marks.push(self.undo.activations.len());
    let mut frame = Frame::for_definition(def.params.iter().map(|param| param.name.as_str()));
    for name in def.vararg.iter().chain(&def.kwarg) {
      frame.vars.insert(name.as_str().into(), Ty::External);
    }
    self.fresh_star_params(def, &mut frame);
    self.hold_enclosed(def, &mut frame);
    let relied = (self.relied.on_declared.get(), self.relied.on_unseen.get(), self.relied.callee);
    for (name, ty) in declared {
      frame.hold(name, self.declared_value(&ty));
    }
    let ctx = FnCtx {
      func: Some(id),
      params: def.params.iter().map(|param| param.name.clone()).collect(),
      ..FnCtx::default()
    };
    let wrote_unknown = crate::heap::wrote_unknown_mark();
    self.run_definition(def, id, ctx, frame);
    self.relied.on_declared.set(relied.0);
    self.relied.on_unseen.set(relied.1);
    self.relied.callee = relied.2;
    self.scope = outer;
    crate::heap::forget_wrote_unknown_since(wrote_unknown);
    self.undo_definition();

    self.self_calls.truncate(self_calls);
    self.late_calls.truncate(late_calls);
    self.diagnostics[self.current].items.split_off(reported)
  }

  /// Adds what was found only with parameters taken to be what they are declared to be: none of
  /// it is proven. A `reveal_type` says what is known with the annotations.
  pub(super) fn add_found_as_declared(&mut self) {
    for (diagnostics, found) in self.diagnostics.iter_mut().zip(std::mem::take(&mut self.declared.found)) {
      let items = &mut diagnostics.items;
      let revealed: HashSet<TextRange> = found
        .iter()
        .filter(|finding| finding.rule == Rule::RevealType)
        .map(|finding| finding.span)
        .collect();
      items.retain(|item| item.rule != Rule::RevealType || !revealed.contains(&item.span));
      for finding in found {
        let known = items.iter().any(|item| {
          item.span == finding.span
            && item.rule.problem() == finding.rule.problem()
            && (item.rule != Rule::RevealType || *item == finding)
        });
        if !known {
          items.push(finding);
        }
      }
    }
    self.drop_reported_where_raised();
  }

  /// A call that may fail inside what it calls is not reported where what fails there is reported
  /// itself, as in [`TyCheck::report`]: here for what was reported there only later.
  pub(super) fn drop_reported_where_raised(&mut self) {
    let modules: HashMap<&str, usize> = self.index.paths.iter().enumerate().map(|(id, path)| (path.as_str(), id)).collect();
    let itself = |module: usize, call: &Diagnostic| {
      call.rule == Rule::MayFail
        && call.labels.iter().any(|raised| {
          let module = match &raised.file {
            Some(file) => modules.get(file.as_str()).copied(),
            None => Some(module),
          };
          module.is_some_and(|module| {
            self.diagnostics[module].items.iter().any(|found| {
              found.span == raised.span
                && found.rule != Rule::MayFail
                && call.message.ends_with(found.message.as_str())
            })
          })
        })
    };
    let kept: Vec<Vec<bool>> = self
      .diagnostics
      .iter()
      .enumerate()
      .map(|(module, diagnostics)| diagnostics.items.iter().map(|item| !itself(module, item)).collect())
      .collect();
    for (diagnostics, kept) in self.diagnostics.iter_mut().zip(kept) {
      let mut kept = kept.into_iter();
      diagnostics.items.retain(|_| kept.next().unwrap_or(true));
    }
  }
}
