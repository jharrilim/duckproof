//! What the checker keeps as it goes, by what it is about; and changing it for the length of one
//! piece of work.
//!
//! [`TyCheck`] holds one of each struct here. What a piece of work runs in (nothing reported, inside a
//! condition, a flag for the expression being inferred) is put back once it is done, however it
//! ends: `work` is a closure, so that a `return` or a `?` in it leaves the closure and not what puts
//! the state back.

use super::*;

/// An expression, with the module it is in: another module, whose code may run before a flag about the
/// expression is asked for, has expressions of the same numbers.
pub(super) type Place = (usize, ExprId);

impl TyCheck<'_> {
  /// Expression `id` of the module whose code is being inferred.
  pub(super) fn here(&self, id: ExprId) -> Place {
    (self.current, id)
  }

  /// Runs `work` with `field` holding `value`, and puts back what it held. What `work` gives, and
  /// what it left in the field.
  pub(super) fn with<F, T>(
    &mut self,
    field: impl Fn(&mut Self) -> &mut F,
    value: F,
    work: impl FnOnce(&mut Self) -> T,
  ) -> (T, F) {
    let outer = std::mem::replace(field(self), value);
    let result = work(self);
    let left = std::mem::replace(field(self), outer);
    (result, left)
  }

  /// Runs `work` without reporting what it finds: a later pass will, or it is no failure of the
  /// program.
  pub(super) fn quietly<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
    self.quietly_if(true, work)
  }

  /// [`Self::quietly`], if `quiet`.
  pub(super) fn quietly_if<T>(&mut self, quiet: bool, work: impl FnOnce(&mut Self) -> T) -> T {
    self.quiet += u32::from(quiet);
    let result = work(self);
    self.quiet -= u32::from(quiet);
    result
  }

  /// Runs `work`, which the program may not reach: what fails in it is not certain to.
  pub(super) fn in_condition<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
    self.in_condition_if(true, work)
  }

  /// [`Self::in_condition`], if `conditional`.
  pub(super) fn in_condition_if<T>(&mut self, conditional: bool, work: impl FnOnce(&mut Self) -> T) -> T {
    self.conditional += u32::from(conditional);
    let result = work(self);
    self.conditional -= u32::from(conditional);
    result
  }

  /// Runs `work` apart from what was worked out before it: what it gives, and whether that relied on
  /// an annotation (see [`Relied::on_declared`]). It is for the caller to say whether what
  /// is being inferred does too.
  pub(super) fn relying_apart<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> (T, bool) {
    self.with(|this| this.relied.on_declared.get_mut(), false, work)
  }
}

/// Going through functions once more, with their parameters as they are declared.
#[derive(Default)]
pub(super) struct AsDeclared<'m> {
  /// A body is being gone through with its parameters as they are declared.
  pub(super) now: bool,
  /// The function being gone through will be again, with its parameters as they are declared: the
  /// ones defined in it are left for then.
  pub(super) later: bool,
  /// The functions that are to be gone through as they are declared once every module has run (see
  /// [`TyCheck::check_function_as_declared`]).
  pub(super) to_check: Vec<ToCheckAsDeclared<'m>>,
  /// What was found with parameters taken to be what they are declared to be, for each module.
  pub(super) found: Vec<Vec<Diagnostic>>,
  /// The statements inferred this way for the file being checked (as [`Budget::definition_work`] counts
  /// the others): apart, so that it takes nothing from what finds errors.
  pub(super) work: u64,
  /// The functions written in each class, once every module has run; and from then on, what the
  /// objects of each class are declared to have, as it is asked for (see
  /// [`AsDeclared::attributes`]).
  pub(super) methods_of: Option<HashMap<usize, Vec<usize>>>,
  pub(super) attributes: std::cell::RefCell<HashMap<usize, DeclaredAttributes>>,
  /// While a function is gone through as it is declared, what it was told objects of each class
  /// it asked about are declared to have (see [`AsDeclared::attributes`]): it is gone
  /// through again if that is no longer so once the others have been.
  pub(super) seen: std::cell::RefCell<Option<DeclaredSeen>>,
  /// Where the function being gone through as it is declared recorded what an assignment gives
  /// (in `AsDeclared::attributes_assigned_declared` and `AsDeclared::stored_on_declared`): forgotten before it is gone
  /// through again, which may know more.
  pub(super) writes: Vec<(usize, TextSize)>,
  /// Of `writes`, the places whose values a function gone through again has not yet replaced.
  pub(super) replacing: HashSet<(usize, TextSize)>,
  /// What each assignment to an attribute of the object a method is called on gives, by module and
  /// where it is written; `None` where that is not known.
  pub(super) attributes_assigned: HashMap<(usize, TextSize), Option<Ty>>,
  /// The same, for a method gone through as it is declared: what it gives where that rests on what
  /// its parameters are declared to be (`self.out = out or sys.stdout`).
  pub(super) attributes_assigned_declared: HashMap<(usize, TextSize), Option<Ty>>,
  /// For each attribute name set on something other than `self`, each place it is set: the module,
  /// and where the object starts (`None` for a way of setting it not followed here, `del` or
  /// `setattr`).
  pub(super) stores_not_on_self: HashMap<String, Vec<(usize, Option<TextSize>)>>,
  /// What the object is at each of those places, as gone through: the classes of the project it
  /// may be an object of, or the class itself, `None` where it may be anything.
  pub(super) stored_on: HashMap<(usize, TextSize), Option<Vec<usize>>>,
  /// The same, for a function gone through as it is declared.
  pub(super) stored_on_declared: HashMap<(usize, TextSize), Option<Vec<usize>>>,
  /// Of `attributes`, by class, those that are what some assignment was worked out to give.
  pub(super) attributes_made: std::cell::RefCell<HashSet<(usize, String)>>,
  /// The attributes a method of any class sets on its object, once every class is known.
  pub(super) set_on_first: HashSet<String>,
  /// An object with such an attribute is held where a body is gone through as it is declared.
  pub(super) held_made: std::cell::Cell<bool>,
}

/// What runs, and what is left, where the body being inferred is left part way: a loop by `break`, a
/// `try` or `with` by any way out. A body run inside another starts with none of it.
#[derive(Default)]
pub(super) struct WaysOut<'m> {
  /// For each enclosing loop, the path states that left its body through `break` / `continue`.
  pub(super) loop_exits: Vec<Vec<(Scope, bool)>>,
  /// For each enclosing loop, how many of `pending` are outside it.
  pub(super) loop_pending: Vec<usize>,
  /// What the enclosing `try` and `with` statements of this body run when it is left through
  /// them: a `finally`, or a context manager's `__exit__`. Innermost last.
  pub(super) pending: Vec<Pending<'m>>,
  /// For each `finally` in `pending`, by its index there, the states in which a `return`,
  /// `break`, `continue` or `raise` left its `try` for it.
  pub(super) finally_entries: Vec<(usize, Vec<Scope>)>,
  /// For each enclosing statement that may go on after its body is left part way (a `try`
  /// with handlers), the states in which the body was left.
  pub(super) abandoned: Vec<Vec<Scope>>,
}

/// Which loop one is.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum LoopKey {
  /// By its module and the expression it tests or goes through.
  Written(usize, ExprId),
  /// Asking an iterator for its items, one after another, by the `__next__` it is asked with.
  Asking(crate::FuncId),
}

/// The loops being inferred, and what is named the same in each pass through one.
#[derive(Default)]
pub(super) struct Loops {
  /// The loops being inferred, innermost last, by number; and the number of each loop, by its
  /// module and the expression it tests or goes through. A loop has the same number each time
  /// it is inferred (a loop in another goes through more than once), so that the state before
  /// a loop that contains it settles.
  pub(super) active: Vec<u32>,
  pub(super) numbers: HashMap<LoopKey, u32>,
  /// For each loop being inferred, innermost last: which loop, the run it is in, and how many
  /// runs of each function the current pass through it has started.
  pub(super) runs: Vec<LoopRuns>,
  /// The states in which the body of the loop last inferred was left through `break`, in
  /// its last pass.
  pub(super) last_breaks: Vec<Scope>,
  /// How many times a loop has not settled, and everything was forgotten; see
  /// [`TyCheck::infer_loop`].
  pub(super) lost_track: u32,
  /// The activation of a run started in a pass through a loop, by the loop, the run the loop
  /// is in, the function and how many runs of it the pass started before. Each pass gives
  /// the same runs the same activations, as it gives the same loops the same numbers: what
  /// the functions they define close over is then the same frame each time round, rather
  /// than one more each time, and the state before the loop settles.
  pub(super) pass_activations: HashMap<(u32, u32, usize, u32), u32>,
  /// The name of an object made in a silent pass through a loop, by the loop, the run it is
  /// in, where the object was made and how many objects were made there before in the pass.
  /// Each pass's object is given the name the first pass's got, where the passes are joined:
  /// a loop that makes an object each time round is then not left with one more each pass,
  /// written on the next (through what stands for it), and so never the same twice.
  pub(super) pass_objects: HashMap<(u32, u32, crate::heap::MadeAt, u32), crate::ty::ObjectRef>,
}

/// What may be raised, and what catches it.
#[derive(Default)]
pub(super) struct Raising {
  /// What the enclosing `try` statements would catch, in this body and the calls that led to
  /// it: a failure one of them catches is not reported.
  pub(super) catching: Vec<CatchFrame>,
  /// A failure was found, on every path to it, that an enclosing `try` catches: the rest of
  /// that `try`'s body does not run.
  pub(super) caught: Option<usize>,
  /// An expression of the statement being inferred raised, on every path from the start of the
  /// statement: the state where it did. Nothing after it in the statement runs (see
  /// [`TyCheck::infer_stmt`]).
  pub(super) stopped: Option<Box<Scope>>,
  /// How many stores were kept for handlers when it was stopped (see [`crate::heap::stores_held`]).
  pub(super) stopped_held: usize,
  /// How deep in conditions the statement being inferred began, and in which run of a body.
  /// `None` for one of several things it may do (see [`TyCheck::as_one_of_several`]).
  pub(super) statement_began: Option<(u32, u32)>,
  /// For each `try` with handlers around this point, the states a handler may start from,
  /// recorded statement by statement in its body (see [`TyCheck::record_try_state`]).
  pub(super) try_states: Vec<TryStates>,
  /// A statement of a `try` body is being recorded: a body followed counts if it changed, on
  /// any path, what was there when the statement began.
  pub(super) in_try_statement: bool,
  /// How many function bodies have been followed, or taken from their summaries, so far: a
  /// statement that followed none changed nothing but by its own stores.
  pub(super) bodies_followed: u64,
  /// Of [`Raising::bodies_followed`], those already put down to a statement of a `try` body.
  pub(super) bodies_attributed: u64,
  /// How many `try`s whose handlers catch only `ImportError` are being gone through, and what
  /// has been raised in them (see [`Raises`]).
  pub(super) watched: usize,
  pub(super) seen: Raises,
  /// While a `__getattr__`, a property's getter or a descriptor's `__get__` is followed (see
  /// [`TyCheck::follow_read_hook`], [`TyCheck::or_getattr`]): for each `raise` statement
  /// reached, whether it raises `AttributeError`.
  pub(super) raised: Option<Vec<Raised>>,
  /// The program on each path on which the read in progress raised, and how many calls deep
  /// the read is (see [`TyCheck::going_on_if_raised`]).
  pub(super) paths: Option<(usize, Vec<Scope>)>,
  /// How many `except` handlers are running: inside one, and in what it calls, `sys.exc_info()`
  /// gives the exception it handles. See `Scope::handling_floor`.
  pub(super) handling: u32,
}

/// What the call last made left to say of itself, besides what it gave.
#[derive(Default)]
pub(super) struct LastCall {
  /// Why the last call that would have been followed was not; see [`call::Cut`].
  pub(super) cut: Option<call::Cut>,
  /// What the summary applied for the last call not followed says it may return.
  pub(super) summarized: Option<Ty>,
  /// Why the last call skipped as [`call::Skipped::NotRun`] was, for `--why`.
  pub(super) skipped_because: &'static str,
  /// Whether some path of the call last evaluated returned, rather than raised.
  pub(super) returned: bool,
  /// The statement just inferred is a call that gave nothing known: one that is not followed.
  pub(super) unfollowed: bool,
  /// What the body of the call last evaluated yielded, if it was all seen.
  pub(super) yielded: Option<Ty>,
  /// What the generator made by the call being dispatched gives, worked out with the
  /// arguments it was called with.
  pub(super) generated: Option<Ty>,
}

/// The calls remembered (`remember.rs`), and what tells whether they still hold.
#[derive(Default)]
pub(super) struct Remembering {
  /// Calls followed to their end, remembered to be taken again; see `remember.rs`.
  pub(super) calls: remember::RememberedCalls,
  /// How often remembering them paid.
  pub(super) stats: remember::RememberStats,
  /// Counts changes to what the checker knows of classes and functions (a class patched, a
  /// function altered, what a class holds committed or made volatile): a call during which it
  /// moves is not remembered.
  pub(super) world_epoch: u64,
  /// Counts changes to what the checker knows of functions (one altered, replaced or
  /// released): a remembered call is not taken again once it moves.
  pub(super) function_epoch: u64,
  /// While calls are being remembered, how many recordings are open, and every function a
  /// call was made of since the outermost began, followed or cut short.
  pub(super) recordings: u32,
  pub(super) reached_log: Vec<crate::FuncId>,
}

/// How what is about to be inferred is used where it is written, which decides what it does.
#[derive(Default)]
pub(super) struct Usage {
  /// A generator expression about to be inferred that is gone through where it is written.
  pub(super) consumed_now: Option<Place>,
  /// A generator expression handed to `dict`, which makes a dict of the pairs it gives.
  pub(super) pairs_wanted: Option<Place>,
  /// A generator expression handed to `any` (`true`) or `all` (`false`), which go through it
  /// only until an item is that truthy.
  pub(super) stops_when: Option<(Place, bool)>,
  /// The comprehension being gone through stops (as `Usage::stops_when` says) after an element that
  /// may decide.
  pub(super) stopping: Option<bool>,
  /// An `object.__dict__` that is only read where it is written: gone through, indexed, or
  /// asked for its items. What the object holds, which nothing can change through it.
  pub(super) reading_dict: Option<Place>,
  /// A builtin being called was handed something that cannot be gone through: the call
  /// raises.
  pub(super) consumed_not_iterable: bool,
  /// The arguments of the builtin being called that may not be `None` (see
  /// [`library::refuses_none`]), until one is found to be.
  pub(super) refusing_none: Option<RefusingNone>,
  /// The call being inferred is handed straight to a builtin that goes through what it gives.
  pub(super) generator_now: bool,
  /// The call being awaited where it is made (`await f(x)`), with the module it is written
  /// in: a coroutine function it calls runs then, rather than being left for later.
  pub(super) awaited_call: Option<Place>,
  /// The awaited call ran a coroutine function's body: what it gave is what awaiting gives.
  pub(super) awaited_followed: bool,
  /// The next [`TyCheck::call_value`] is awaited (`async with` entering or leaving): a
  /// coroutine function runs then.
  pub(super) awaiting_value: bool,
  /// The value of the augmented assignment being inferred: `x + y` standing for `x += y`.
  pub(super) augmented: Option<Place>,
  /// While an attribute is updated from itself with a number or string written out (`C.n += 1`),
  /// its name: the value written stays plain if the attribute was (see
  /// [`ClassInfo::impure_writes`]).
  pub(super) plain_update: Option<String>,
  /// The item assigned to was read first (`row[i] += 1`): where it is not there, reading it said so.
  pub(super) item_read: bool,
  /// The divisor of the division being inferred is a number written out.
  pub(super) literal_divisor: bool,
  /// The call about to be evaluated gives `*args` items of a number not known: the one extra
  /// positional argument is what `*args` is (see `Binding::rest`). Taken where the frame is
  /// made.
  pub(super) varargs_unknown_length: bool,
  /// For the call about to be followed: what `isinstance` tests found of the objects given by
  /// name, by the parameter each is bound to. Taken when the body starts.
  pub(super) entry_class_tests: Vec<(String, Vec<(usize, bool)>)>,
  /// What a call hands on goes to a function of the project's that ran without being followed (see
  /// `TyCheck::unevaluated`), until its arguments are given up on.
  pub(super) handing_to_project: bool,
  /// The modules whose namespaces are being handed to code that is not followed.
  pub(super) handing_namespaces: Vec<usize>,
}

/// Which modules have run, and what importing them does.
#[derive(Default)]
pub(super) struct Imports<'m> {
  /// Project modules that have run, in the order they ran: those that ran since a state was
  /// taken are put back with it (see `TyCheck::put_back_scope`).
  pub(super) ran: Vec<usize>,
  /// The modules that have run in the program being checked, in the order they started.
  pub(super) order: Vec<usize>,
  /// The modules the program being checked has imported so far, by running them or doing
  /// again what they did.
  pub(super) here: crate::hash::HashSet<usize>,
  /// The modules whose bodies have started running, in any program or a run that may have
  /// been.
  pub(super) ran_before: HashSet<usize>,
  /// The modules whose import raised (5.4.1): not imported, and run again where they are next
  /// imported, but not as programs of their own.
  pub(super) failed: crate::hash::HashSet<usize>,
  /// What importing each module did, in the program it first ran in: done again where a later
  /// program imports it, which does not run it again (see `TyCheck::import_again`).
  pub(super) runs: Vec<Option<std::rc::Rc<imports::ModuleRun>>>,
  /// Counts the changes to `Imports::here` and `Imports::runs`.
  pub(super) generation: u64,
  /// What the modules that ran in an earlier program, and not in this one, changed, as of a
  /// count of `Imports::generation`; see `TyCheck::forget_changed_elsewhere`.
  pub(super) elsewhere_changes: Option<(u64, std::rc::Rc<imports::ElsewhereChanges>)>,
  /// For each module of the project, the modules that import it.
  pub(super) importers: std::cell::OnceCell<Vec<Vec<usize>>>,
  /// How many imports by a name not known this program has made so far (see
  /// `TyCheck::imported_by_name`): a module whose run made one did what it did from what was
  /// not known there.
  pub(super) by_unknown_name: u64,
  /// The unknown reads of the runs this program has made or done again, in order (see
  /// `imports::ReadPath`): a run's record holds those made and done again while it ran.
  pub(super) carried_reads: Vec<imports::ReadPath>,
  /// Project modules imported where they could not be run (in a call followed, or a loop's
  /// silent passes): they may have run there, and been changed, before they are run here.
  pub(super) unrun: HashSet<usize>,
  /// For each function, the project modules its body imports that had not run when its
  /// definition was checked: they run there only if the function runs, so they are taken to
  /// have run unseen ([`Imports::unrun`]) only if it is released before they run.
  pub(super) in_body: HashMap<usize, Vec<usize>>,
  /// The functions whose body imports a module by a name not known, found where their
  /// definition was checked: that import is made only where the function runs (8.7), so it
  /// is made where the function is called, or where it is released.
  pub(super) by_name_in_body: HashMap<usize, library::importlib::Reach>,
  /// The modules run where an import by a name not known may have imported them, and put
  /// back to not having run, with what they changed kept (see `TyCheck::run_modules_not_run`).
  pub(super) unseen_runs: crate::hash::HashSet<usize>,
  /// The modules imported somewhere with a block for running as the program, and the block,
  /// to be gone through once every program has run (see `TyCheck::check_main_blocks`).
  pub(super) main_blocks: Vec<(usize, &'m [hir::Stmt])>,
}

/// Coroutines, and the calls that make one.
#[derive(Default)]
pub(crate) struct Coroutines {
  /// Whether any file defines a coroutine function.
  pub(super) any: bool,
  /// The last coroutine made: the module and the call that made it, and the function's name.
  pub(super) made: Option<(usize, ExprId, String)>,
  /// The statements that are a call of something not known where they were gone through.
  pub(super) calls_not_known: HashSet<(usize, ExprId)>,
  /// The statements that are a call, by module: the name of the coroutine function whose coroutine each
  /// makes and drops, or `None` where one was found to do something else.
  pub(crate) calls_dropped: crate::hash::IndexMap<(usize, ExprId), Option<String>>,
}

/// What the project's modules answer through a `__getattr__` of their own (3.3.2.1).
#[derive(Default)]
pub(super) struct ModuleGetattr {
  /// For a project module with a `__getattr__` and a name it was asked for: whether that
  /// `__getattr__` raises on every path for the name.
  pub(super) raises: std::cell::RefCell<HashMap<(usize, String), bool>>,
  /// What a module's `__getattr__` last gave for a name, asked as for `ModuleGetattr::raises`: what
  /// reading the name from the module gives (3.3.2.1).
  pub(super) answers: HashMap<(usize, String), Ty>,
  /// The module and name of the attribute being read, when the module is still running and
  /// has not yet bound the `__getattr__` it has further down: Python does not ask it.
  pub(super) not_yet: Option<(usize, String)>,
}

/// The calls being followed. A module imported inside one starts with none of it.
#[derive(Default)]
pub(super) struct Following {
  /// Greater than zero while a function body is being re-evaluated for a call.
  pub(super) depth: u32,
  /// The calls being followed, innermost last: each function, and what it was handed, each as it
  /// was given and as what it held then.
  pub(super) running: Vec<(usize, Vec<(Ty, Ty)>)>,
  /// Where the calls being followed inside the outermost one are made, innermost last: the module
  /// and the call.
  pub(super) calls: Vec<(usize, TextRange)>,
  /// How many calls from code not itself in a call are being followed, each to be put back
  /// as it was if its budget runs out.
  pub(super) restoring: u32,
  /// How many bodies are being followed on a copy of the state that is then dropped.
  pub(super) trying: u32,
  /// What has been found to fail, for certain, inside the outermost call being evaluated:
  /// the module it is in and the error.
  pub(super) failures: Vec<(usize, Diagnostic)>,
  /// What has been found to fail on some paths, not all, inside the outermost call.
  pub(super) may_fail: Vec<(usize, Diagnostic)>,
}

/// What is given attributes under names that are not known.
#[derive(Default)]
pub(crate) struct GivenUnseen {
  /// The classes that have been given values under names not known (see [`GIVEN_BY_NAME`]), on
  /// some path: only these need asking.
  pub(super) by_name_seen: HashSet<usize>,
  /// What [`GIVEN_FROM`] has been for each of those classes, in any run of any module: what it
  /// may be where one of those runs may have been done again.
  pub(super) from_ever: HashMap<usize, Ty>,
  /// Modules given names not known, so far: by `setattr`, or through their namespace, under
  /// names not known (see `TyCheck::given_attributes_unseen`).
  pub(super) modules: HashSet<usize>,
  /// Modules that may have been given names not known through `sys.modules`, so far: set on
  /// where read out of it and not known to be that module (under a name not known, through a
  /// method of it, or by code running unseen that sets something on what it reads out of
  /// it). `GivenUnseen::all_through_sys_modules` for any module, from then on. A module is rarely
  /// given names this way: what it lacks is still said, as a warning.
  pub(super) through_sys_modules: HashSet<usize>,
  pub(super) all_through_sys_modules: bool,
  /// The classes that, or an object of which, the project's own code sets attributes on under
  /// names that are not known (`setattr(obj, name, value)`, `obj.__dict__.update(values)`), or
  /// hands to a function of the project that is not followed. Code outside the project is not
  /// counted: nothing says that it sets any. Nor is an object not known at all, which most projects
  /// of some size set attributes on so somewhere: it would put every class in doubt.
  pub(crate) classes: HashSet<usize>,
  /// The same of the standard library's modules and classes, by name (`json`, `threading.Thread`).
  pub(super) stubs: HashSet<String>,
  /// Names worked out, not written where they are used, that something is given an attribute under.
  pub(crate) names_worked_out: HashSet<String>,
}

/// What checking a definition did that is undone after: its body does not run when it is defined (8.7).
#[derive(Default)]
pub(super) struct Undone {
  /// While a function's definition is checked: what was there before the check changed a
  /// class or function of the program, by the level of definitions it is in (see
  /// [`TyCheck::undo_mark_class`]). The body does not run when it is defined (8.7), so what it would
  /// do is undone once the check is over.
  pub(super) log: Vec<Undo>,
  /// Where in `Undone::log` each definition being checked began, outermost first.
  pub(super) marks: Vec<usize>,
  /// The bodies begun while a definition is checked, the checked body included: a function
  /// whose home is one of them is one the body makes (see `release_function`).
  pub(super) activations: Vec<u32>,
  /// Where in `Undone::activations` each definition being checked began.
  pub(super) activation_marks: Vec<usize>,
}

/// How much more is to be done before giving up, and what has been.
#[derive(Default)]
pub(super) struct Budget {
  /// Statements the piece of work in progress may still infer; see [`TyCheck::with_budget`].
  pub(super) fuel: u64,
  /// What is left of [`super::RUNS_BUDGET`].
  pub(super) for_runs: u64,
  /// The budget ran out. Everything in progress unwinds without doing more.
  pub(super) exhausted: bool,
  /// Statements inferred so far, in all.
  pub(super) work: u64,
  /// Of those, the ones inferred for the definitions of the file being checked.
  pub(super) definition_work: u64,
}

/// What each definition, or call that makes a class, made: run again, it is the same.
#[derive(Default)]
pub(super) struct Defined {
  /// The function made by evaluating a definition in a run, by the definition and the run's
  /// activation: evaluated again in the same run (in a loop), it is the same function.
  pub(super) functions: HashMap<(usize, u32), usize>,
  /// The class made by a class statement in a run, by the statement and the run's activation:
  /// run again in the same run (in a loop, or in a call made again on each pass through one),
  /// it is the same class, as a definition is the same function. Otherwise each pass makes a
  /// new class, and whatever holds the class or its instances across passes holds one more
  /// each time, so that the loop never settles.
  pub(super) classes: HashMap<(usize, u32), usize>,
  /// The number of the next write to the store (see [`crate::heap::next_write`]) when a run
  /// with each activation first started: what its `def`s make can be in no object written
  /// before.
  pub(super) activation_writes: HashMap<u32, u64>,
  /// The class each class of the library that is held as a class of the project stands for
  /// (`threading.local`, see `library::threading`): what its objects are made of, by the stub
  /// of the library class, and that class back from it.
  pub(super) library_classes: HashMap<u32, usize>,
  pub(super) library_class_of: HashMap<usize, Ty>,
  /// The class each `type(name, bases, namespace)` call makes, by where the call is, whether
  /// it is made where a definition is checked on its own, its base and its name. Nothing such
  /// a check does is kept (see [`Undone::log`]), so the class it makes, out of a name
  /// and a namespace not known there, is not the one a call followed makes; and a class made
  /// from another base or under another name is another class.
  pub(super) made_types: HashMap<(usize, ExprId, bool, usize, String), usize>,
  /// The class `type.__new__(M, name, bases, namespace)` made outside a metaclass, by the call
  /// (its module and name), the metaclass and the bases: called again with those, the same
  /// class. Each call of `six.with_metaclass` goes through one such call, for each metaclass.
  pub(super) types_made_with: HashMap<(usize, ExprId, usize, Vec<usize>), usize>,
  /// The class `type(name, bases, namespace)` made, by the call (its module and name), where
  /// what it inherits from is not known: one that inherits from something not known.
  pub(super) opaque_types: HashMap<(usize, ExprId), usize>,
}

/// What modules that may run again changed, and those that do.
#[derive(Default)]
pub(super) struct RunAgain {
  /// What modules that have run, and may run again, changed of the objects there were before
  /// they ran: a module imported by a name not known may be one of them, and change those
  /// again. A module whose import raised (5.4.1); for a file that ran as a program of its own,
  /// see `Programs::script_runs`.
  pub(super) changes: crate::hash::IndexMap<crate::ty::ObjectRef, ()>,
  /// The module-level variables a module whose import raised wrote: where it may run again, imported
  /// by a name not known, they are not known.
  pub(super) module_writes: crate::hash::IndexMap<(usize, String), ()>,
  /// Likewise what such modules wrote on classes, by class and name.
  pub(super) class_writes: crate::hash::IndexMap<(usize, String), ()>,
  /// The closures whose variables such a module changed: where it may run again, imported by a name not
  /// known, they are not known.
  pub(super) closures: crate::hash::IndexMap<u32, ()>,
  /// What such modules did to functions and classes that is not followed.
  pub(super) did: Vec<std::rc::Rc<imports::RunDid>>,
  /// The modules that ran in an earlier program and are run again in the program being
  /// checked where it imports them, rather than doing again what they did there: each holds
  /// an object of a module run again here, in place of which that run made another (see
  /// `TyCheck::run_here_again`).
  pub(super) here: crate::hash::HashSet<usize>,
  /// The modules being run again in this program, each with what its variables held after its
  /// run in an earlier program.
  pub(super) before_here: HashMap<usize, crate::hash::IndexMap<String, Ty>>,
}

/// What the programs checked so far did, each file nothing imports being one (9.1).
#[derive(Default)]
pub(super) struct Programs {
  /// The modules that have run only as a program's own file, as `__main__`, and not since as
  /// an import: imported in a later program, each runs its body then, under its own name, as
  /// a module of its own (5.3, 9.1).
  pub(super) ran_as_script_only: crate::hash::HashSet<usize>,
  /// What each of those changed, ran as a program: what an import by a name not known may have
  /// it change again, where it could not be run as an import there (see
  /// `TyCheck::run_modules_not_run`).
  pub(super) script_runs: HashMap<usize, imports::ScriptRun>,
  /// Those of them whose code reads the module's own name, which is all that runs otherwise
  /// imported than as `__main__` (see `imports::reads_own_name`).
  pub(super) scripts_reading_name: HashSet<usize>,
  /// What the programs checked so far did that lasts only as long as the program (9.1): what
  /// each did to functions (handed them to code not followed, renamed them, ...) and classes
  /// (handed them on, gave them attributes under names not known, ...) that is not followed,
  /// and the names it may have assigned on any class. Each program starts without them; what runs
  /// once every program has (see `TyCheck::infer`) has them all.
  pub(super) functions: HashMap<usize, imports::FunctionHandled>,
  pub(super) classes: HashMap<usize, imports::ClassFacts>,
  /// What was done to each class, as its module's body left it: what each program starts
  /// from (9.1), by class. `None` for one no module's body has finished making.
  pub(super) class_base: Vec<Option<imports::ClassFacts>>,
  pub(super) assigned: crate::hash::HashSet<String>,
  /// The module-level variables some program left otherwise than the module's body did, by
  /// module and name: not known once every program has run.
  pub(super) module_writes: crate::hash::IndexMap<(usize, String), ()>,
  /// What each program wrote on classes, for what is checked once every program has run.
  pub(super) class_writes: Vec<((usize, String), Ty)>,
  /// The closures whose variables some program left otherwise than the body of the module that
  /// made them did, by the run they were kept for: not known once every program has run.
  pub(super) closures: HashSet<u32>,
}

/// What the thing being worked out rests on that may not hold.
#[derive(Default)]
pub(super) struct Relied {
  /// Something worked out in the statement or expression being inferred used a type taken on
  /// trust from an annotation; see [`Ty::Declared`].
  pub(super) on_declared: std::cell::Cell<bool>,
  /// What something found in the statement being inferred relied on that is not proven, though no
  /// annotation says it, as the note for it: a class given attributes under names that are not
  /// known (see [`ClassInfo::set_by_name`]), or a method an object may have something in place of
  /// (see [`TyCheck::note_perhaps_hidden`]).
  pub(super) on_unseen: std::cell::Cell<Option<&'static str>>,
  /// Set when an argument is found to lack what a parameter needs only by a stub's list of
  /// what an object of the standard library, or a builtin value, has.
  pub(super) on_stub: std::cell::Cell<bool>,
  /// Set when what was found about a collection rests on its holding an element: the length
  /// of a list, set or dict is not known, and one that holds nothing breaks no requirement on
  /// its elements.
  pub(super) on_element: std::cell::Cell<bool>,
  /// Set when a value that may be one of several things fails as one of them only: nothing shows that
  /// it is ever that one there.
  pub(super) on_some: std::cell::Cell<bool>,
  /// Set when what is said of a value rests on no version of CPython giving its class a name (see
  /// [`TyCheck::never_has`]).
  pub(super) on_never_has: std::cell::Cell<bool>,
  /// Whether finding what the call being made calls relied on an annotation (see
  /// `Relied::on_declared`), as its arguments are matched to its parameters.
  pub(super) callee: bool,
  /// Whether, in the body being gone through, some value came by way of something not proven and
  /// was kept (see [`TyCheck::assign`]): what rests on such a value says that it may.
  pub(super) held_unseen: std::cell::Cell<bool>,
  /// What the errors being reported rest on, which may not hold: they are warnings, with this
  /// said of them.
  pub(super) note: Option<&'static str>,
  /// What is being reported is so whatever the object is, so that it does not rest on the type it
  /// was declared to be of.
  pub(super) whatever_it_is: bool,
  /// The diagnostic being reported is an attribute missing from an object whose class sets it
  /// in a method: missing only until that method runs. On a path that may not be taken, it
  /// says more about when the methods run than about the attribute.
  pub(super) missing_for_now: bool,
}

/// What runs once an object is collected.
#[derive(Default)]
pub(super) struct Collected {
  /// The `__del__` methods of the classes defined so far.
  pub(super) finalizers: Vec<crate::FuncId>,
  /// How many of `finalizers` there were when they were last run after a statement, whether
  /// that run forgot an object it did not lose, and the state it left: run again on it, they
  /// would change nothing.
  pub(super) finalized: Option<(usize, bool, Box<Scope>)>,
  /// Functions Python calls with what they were handed once an object is collected, or at
  /// exit (`weakref.finalize`): each, with its arguments, the object first for a method.
  pub(super) hooks: Vec<(crate::FuncId, Vec<Ty>)>,
  /// For each of `Collected::hooks`, the store as running it last left it: run again on that
  /// same store, it would change nothing.
  pub(super) hooks_left: Vec<usize>,
}

/// What a table nothing changes was found to hold.
#[derive(Clone, Copy)]
pub(super) enum OnlyValues {
  No,
  Yes,
  OfClass(usize, crate::ty::ObjectRef),
}

/// What the project's files say of names, whatever has run.
#[derive(Default)]
pub(crate) struct Names {
  /// For each module, the names a star import bound that a statement of the module also
  /// binds: rebound, though the module's own statements bind them once.
  pub(super) star_shadowed: Vec<Vec<String>>,
  /// For each module, its names bound once to a dict, list or set that nothing in the project
  /// changes: its own file only reads from them, and no other file names them (see
  /// [`hir::Module::only_read`]).
  pub(super) unchanged: Vec<Vec<String>>,
  /// For each module, its [`hir::Module::bound_once`] names no file of the project sets as an
  /// attribute or names in a string: what they hold when a body runs is what they were bound to.
  pub(super) steady: Vec<std::sync::Arc<[String]>>,
  /// Of the objects `unchanged` names hold, which hold only values, and for one of a class built on `dict`,
  /// the class and the dict it is: that stays so.
  pub(super) only_values: std::cell::RefCell<HashMap<crate::ty::ObjId, OnlyValues>>,
  /// For each module, what its imports under `if TYPE_CHECKING:` bind (see [`TyCheck::type_only`]).
  pub(super) type_only: Vec<std::cell::OnceCell<HashMap<String, imports::TypeOnly>>>,
  /// The names each module reads attributes under, once asked for (see
  /// [`TyCheck::reads_attribute`]).
  pub(super) attributes_read: Vec<std::cell::OnceCell<HashSet<String>>>,
  /// Attribute names asked about with `hasattr(object, "name")`, anywhere in the project.
  pub(super) probed: HashSet<String>,
  /// The tests that names nothing defines are read under, by module and place: whether each came out
  /// false, and true, where the code was gone through.
  pub(super) outcomes: HashMap<(usize, TextRange), [bool; 2]>,
  /// See `Analysis::read_of_tested`.
  pub(crate) read_of_tested: HashMap<usize, HashSet<AttributeRead>>,
  /// The same where the class was not known yet, by the module and the name it is bound to there.
  pub(crate) read_of_named: HashMap<(usize, String), HashSet<AttributeRead>>,
}

/// The attributes the project's code assigns, by name.
#[derive(Default)]
pub(crate) struct Assigned {
  /// Every attribute name any file of the project assigns on anything.
  pub(super) anywhere: HashSet<String>,
  /// The same, not counting those assigned on `self`.
  pub(crate) not_on_self: HashSet<String>,
  /// The names of [`ASKED_OF_TYPES`](super::ASKED_OF_TYPES) some file writes in a string that is not
  /// the name `hasattr` or `getattr` is given: one may be set by it (`setattr`, a `__dict__`).
  pub(super) special_in_strings: HashSet<String>,
  /// Those assigned on `self` other than by a method on its own first parameter.
  pub(super) on_self_outside_methods: HashSet<String>,
  /// For each name in [`Assigned::not_on_self`], what it is ever given there, when each
  /// place gives it a literal: what an object or class not known to have it may hold under it,
  /// if anything was set. A name given anything else somewhere is not here.
  pub(super) literals: HashMap<String, Ty>,
  /// Of those, the ones that code run so far may have assigned on a class: those of each
  /// module-level statement that has run, of every module that has run (a function can be
  /// called only once the statement that defines it has run), and of each module that may have
  /// run unseen. What the file nothing imports that is being run assigns is apart, in
  /// `Assigned::by_entry`: no other file's program runs it.
  pub(super) so_far: HashSet<String>,
  /// See `Assigned::so_far`.
  pub(super) by_entry: HashSet<String>,
  /// Counts the changes to `Assigned::so_far` and `Assigned::by_entry`, for what was worked out
  /// from them to be redone.
  pub(super) generation: u64,
  /// Whether the project assigns `__class__` anywhere: an object may then be of a class other
  /// than the one it was made of.
  pub(crate) class_reassigned: bool,
}

/// What `--why` explains.
#[derive(Default)]
pub(super) struct Why {
  /// With `--why`: what each expression last gave, by module, to say where an unknown value
  /// came from (see [`TyCheck::note_value_origin`]).
  pub(super) values: HashMap<(usize, ExprId), Ty>,
  /// With `--why`: where the value a variable was last given that is not known came from, by
  /// module, function and name: the expression, and what it was.
  pub(super) origins: HashMap<(usize, Option<crate::FuncId>, String), (TextRange, String)>,
}

impl Names {
  /// Notes what the test at `span` of module `module` came out as: either, where that is not known.
  pub(super) fn note_test(&mut self, module: usize, span: TextRange, truth: Option<bool>) {
    if self.outcomes.is_empty() {
      return;
    }
    if let Some(came_out) = self.outcomes.get_mut(&(module, span)) {
      came_out[0] |= truth != Some(true);
      came_out[1] |= truth != Some(false);
    }
  }

  /// Whether the test at `span` came out, and never as `outcome`: what runs only then never does.
  pub(super) fn never_came_out(&self, module: usize, span: TextRange, outcome: bool) -> bool {
    self
      .outcomes
      .get(&(module, span))
      .is_some_and(|came_out| came_out[usize::from(!outcome)] && !came_out[usize::from(outcome)])
  }
}
