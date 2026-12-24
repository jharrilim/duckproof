//! Calls: matching arguments to parameters, checking them against the callee's duck constraints,
//! then re-evaluating its body with the argument types.

use diagnostics::{Diagnostic, Rule, TextRange};
use hir::{Expr, ExprId, ParamKind, Stmt};
use crate::hash::IndexMap;

use super::library::refuses_none::Place;
use super::{CALL_BUDGET, DECLARED_CALL_BUDGET, FnCtx, METACLASS_BUDGET, SETUP_BUDGET, TEST_BUDGET, TyCheck};
use crate::scope::{Cause, Frame, Scope};
use crate::stubs::StubItem;
use crate::ty::{self, CALL, ClassId, DescriptorKind, FuncId, ITER, ObjectKind, ObjectRef, Ty};

/// Bound on nested call evaluation, so recursive functions terminate.
const MAX_CALL_DEPTH: u32 = 32;

/// How many calls of one function may be evaluated inside each other. Recursion rarely gives a
/// known result, and a function that calls itself twice doubles the work at every level. A
/// renderer walks a tree with one method, though: peewee's `Context.sql` is six deep in an
/// `UPDATE`. A call handed just what a running one was is not followed at all (`eval_call`).
const MAX_REENTRY: u32 = 8;

/// What a parameter that `in` looks through is required to have: `__contains__`, or what makes
/// it iterable.
pub(super) const CONTAINS: &str = "__contains__";

/// The methods that answer the syntax a parameter is used with, which the checker requires of
/// an argument by name: subscripting, assigning or deleting an item, arithmetic, ordering,
/// negation and `len`.
const OPERATOR_METHODS: &[&str] = &[
  "__getitem__",
  "__setitem__",
  "__delitem__",
  "__add__",
  "__radd__",
  "__sub__",
  "__rsub__",
  "__mul__",
  "__rmul__",
  "__truediv__",
  "__rtruediv__",
  "__lt__",
  "__le__",
  "__gt__",
  "__ge__",
  "__neg__",
  "__len__",
];

/// Whether a value of type `ty` may be an iterator (data model, "Iterator Types"), which gives
/// each item once.
pub(super) fn may_be_iterator(ty: &Ty) -> bool {
  match ty.undeclared().0 {
    Ty::Union(members) => members.iter().any(may_be_iterator),
    Ty::Iterator(_) | Ty::View(_, crate::ty::ViewOf::Iterator(_)) => true,
    _ => false,
  }
}

/// What a callable must accept for an argument of type `ty`: its type without its value. An
/// argument that is itself only known by what it must provide says nothing definite.
fn argument_shape(ty: &Ty) -> Ty {
  match ty {
    Ty::Duck(_) | Ty::Callable { .. } | Ty::Error => Ty::External,
    ty => ty.deconst(),
  }
}

/// A call whose callee is not known where it is made, when a method is checked as it is
/// defined, but may be by the end: checked then for swapped arguments, and a function's for
/// whether the arguments fit (a method's are checked with the calls through `self`).
pub(super) struct LateCall<'m> {
  /// The module the call is written in.
  module: usize,
  call: ExprId,
  callee: LateCallee,
  args: &'m [ExprId],
  /// What each argument was where the call is, apart from the store, as for [`SelfCall`].
  arg_tys: Vec<Ty>,
  keywords: &'m [(String, ExprId)],
  keyword_tys: Vec<Ty>,
  /// A handler around the call catches the `TypeError` arguments that do not fit raise.
  caught: bool,
  /// A handler around the call catches what an argument that does not provide what the
  /// function requires makes it raise.
  constraint_caught: bool,
}

enum LateCallee {
  /// `self.attr(...)`, in a method of the class or a function nested in one.
  Method { class: ClassId, attr: String },
  /// A function the module defines after the code that calls it.
  Global(String),
}

/// What a call of something that may be any of several calls in one go: one of them, or
/// classes whose objects the same `__init__` makes, made together.
enum Callee {
  One(Ty),
  Together(Vec<(ClassId, String)>, Ty),
}

/// The parameters of `def`, after the first `skip`, that positional arguments `args` fall on,
/// with the argument each gets.
fn positional_params<'d>(
  def: &'d hir::FunctionDef,
  skip: usize,
  args: &[ExprId],
) -> Vec<(&'d str, ExprId)> {
  def
    .params
    .iter()
    .skip(skip)
    .take_while(|param| param.kind != ParamKind::KeywordOnly)
    .map(|param| param.name.as_str())
    .zip(args.iter().copied())
    .collect()
}

/// Whether `ty`, or an item of it where it is a tuple, may be something not known.
fn lacks_some(ty: &Ty) -> bool {
  match ty {
    Ty::External => true,
    Ty::Union(members) => members.contains(&Ty::External),
    Ty::Tuple(items) => items.iter().any(lacks_some),
    _ => false,
  }
}

/// Whether `callee`, which decorates `def`, is written as an accessor of the property of that name
/// before it: `@name.setter`.
fn is_accessor(exprs: &la_arena::Arena<Expr>, def: &hir::FunctionDef, callee: ExprId) -> bool {
  matches!(&exprs[callee], Expr::Attribute { object, attr }
    if matches!(attr.as_str(), "setter" | "getter" | "deleter")
      && matches!(&exprs[*object], Expr::Name(name) if *name == def.name))
}

/// What the body of a method is given as its first argument (see [`TyCheck::body_given`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BodyGiven {
  /// The object the method is called on.
  Object,
  /// The class of that object.
  Class,
  /// Nothing but what the call passes.
  Nothing,
}

/// A call `self.attr(...)` made in a method of `class`, to be checked against the methods of
/// that name the class and its subclasses turn out to have.
pub(super) struct SelfCall<'m> {
  class: ClassId,
  /// The method the call is written in.
  method: FuncId,
  /// The module the call is written in.
  module: usize,
  call: ExprId,
  attr: String,
  /// Made through `super()`: the method is that of a class after `class`.
  above: bool,
  args: &'m [ExprId],
  /// What each argument was where the call is, apart from the store: the method that made
  /// the call is long finished by the time this is checked.
  arg_tys: Vec<Ty>,
  keywords: &'m [(String, ExprId)],
  keyword_tys: Vec<Ty>,
  /// A call that unpacks something not known: how it is written. Only what is written out
  /// is checked (see [`TyCheck::check_written_out`]).
  spread: Option<&'m hir::Spread>,
}

/// An argument of a call checked once the module has run that does not provide what the
/// function requires of its parameter.
struct LateProblem {
  arg: ExprId,
  arg_ty: Ty,
  /// Which parameter, counting the function's first.
  param: usize,
  reason: String,
  /// What it rests on, for a warning, and whether that is type information; an error if nothing.
  note: Option<(&'static str, bool)>,
}

/// The arguments of one call expression, already inferred.
struct CallArgs<'a> {
  call: ExprId,
  /// Positional arguments.
  args: &'a [ExprId],
  arg_tys: Vec<Ty>,
  keywords: &'a [(String, ExprId)],
  keyword_tys: Vec<Ty>,
  /// What the call hands on of what the function it is in was given, after what is written
  /// out (see [`hir::Expr::ForwardingCall`]). Each is said to be at the call itself.
  handed: Handed,
}

/// What `functools.partial(func, *args, **keywords)` makes: `func`, `args` and `keywords` (each
/// a name and a value), as a [`Ty::Made`] holds them. Nothing for keywords that may or may not
/// be passed (a dict not known unpacked with `**`).
fn make_partial(stub: &crate::ty::StubRef, call: &CallArgs<'_>) -> Option<Ty> {
  let mut positional = call.arg_tys.iter().chain(&call.handed.positional).cloned();
  let function = positional.next()?;
  let held = held_call(function, positional.collect(), call)?;
  Some(Ty::Made(stub.clone(), Box::new(held)))
}

/// A call of `function` with `args` and the keywords of `call`, kept to be made later (see
/// [`partial_parts`]).
fn held_call(function: Ty, args: Vec<Ty>, call: &CallArgs<'_>) -> Option<Ty> {
  if !call.handed.maybe_keywords.is_empty() || call.handed.rest.is_some() {
    return None;
  }
  let keywords: Vec<Ty> = call
    .keywords
    .iter()
    .map(|(name, _)| name.clone())
    .zip(call.keyword_tys.iter().cloned())
    .chain(call.handed.keywords.iter().cloned())
    .map(|(name, value)| Ty::Tuple(vec![Ty::Str(Some(name.into())), value]))
    .collect();
  Some(Ty::Tuple(vec![function, Ty::Tuple(args), Ty::Tuple(keywords)]))
}

/// The function, arguments and keywords a partial holds (see [`make_partial`]).
pub(super) fn partial_parts(made_with: Ty) -> (Ty, Vec<Ty>, Vec<(String, Ty)>) {
  let Ty::Tuple(parts) = made_with else {
    unreachable!("a partial holds a tuple")
  };
  let [function, Ty::Tuple(args), Ty::Tuple(keywords)] = <[Ty; 3]>::try_from(parts)
    .unwrap_or_else(|_| unreachable!("a partial holds its function, arguments and keywords"))
  else {
    unreachable!("a partial holds its function, arguments and keywords")
  };
  let keywords = keywords
    .into_iter()
    .map(|pair| match pair {
      Ty::Tuple(pair) => match <[Ty; 2]>::try_from(pair) {
        Ok([Ty::Str(Some(name)), value]) => (String::from(name), value),
        _ => unreachable!("a keyword is a name and a value"),
      },
      _ => unreachable!("a keyword is a name and a value"),
    })
    .collect();
  (function, args, keywords)
}

/// The class of what calling an `async def` with `yield` in it gives.
const ASYNC_GENERATOR: &str = "types.AsyncGeneratorType";

/// The name of a keyword that may be passed under any name (see [`Handed::maybe_keywords`]):
/// the keys of a dict unpacked with `**` are strings not known.
pub(super) const ANY_KEYWORD: &str = "**";

/// What following a call found to fail: each error, with the module it is in.
pub(super) type Found = Vec<(usize, Diagnostic)>;

/// What was found while one of several callees was called: what was reported, the call's
/// certain failures, and its possible ones, each with the module it is in.
pub(super) struct Findings {
  reported: Found,
  failures: Found,
  may_fail: Found,
}

/// Where the findings stood when one of several callees was about to be called.
pub(super) struct FindingsMark {
  reported: Vec<usize>,
  failures: usize,
  may_fail: usize,
}

/// How [`TyCheck::report_followed`] words what it found.
pub(super) struct Followed {
  /// Begins the message for what is certain to fail.
  pub fails: &'static str,
  /// Begins the message for what fails on some paths.
  pub may_fail: &'static str,
  /// How it was found, after "found by".
  pub how: &'static str,
}

/// Arguments a call hands on as the function it is in was given them: the extra positional
/// ones and the extra keyword ones, with their names.
#[derive(Debug, Clone, Default)]
pub(super) struct Handed {
  pub(super) positional: Vec<Ty>,
  pub(super) keywords: Vec<(String, Ty)>,
  /// Keyword arguments that may or may not be passed: the keys of a dict unpacked with `**`,
  /// which may hold any of them.
  pub(super) maybe_keywords: Vec<(String, Ty)>,
  /// Positional arguments of a number not known, after `positional`, each of this type: the
  /// items of a list or generator unpacked with `*`.
  pub(super) rest: Option<Ty>,
}

/// What a call passes beyond what is written out, when it unpacks something.
pub(super) enum Unpacked<'m> {
  /// What the function it is in was given, handed on (see [`hir::Expr::ForwardingCall`]), and
  /// the call made with arguments not known, for when that is not followed.
  Handed(Handed, ExprId),
  /// `*` and `**` of values found as the call is made (see [`hir::Expr::UnpackingCall`]):
  /// how each argument is passed, and all of them in order.
  Spread(&'m hir::Spread, &'m [ExprId]),
}

/// What a call that unpacks something falls back to where it is not followed.
#[derive(Clone, Copy)]
enum Fallback<'m> {
  /// This expression: the call made with arguments not known.
  Expr(ExprId),
  /// The call made with these values as its arguments, not known how.
  Values(&'m [ExprId]),
}

impl Handed {
  fn is_empty(&self) -> bool {
    self.positional.is_empty()
      && self.keywords.is_empty()
      && self.maybe_keywords.is_empty()
      && self.rest.is_none()
  }
}

impl CallArgs<'_> {
  /// Whether anything is passed at all.
  fn is_empty(&self) -> bool {
    self.args.is_empty() && self.keywords.is_empty() && self.handed.is_empty()
  }

  /// Each positional argument, written out or handed on, with where it is.
  fn positional(&self) -> impl Iterator<Item = (ExprId, &Ty)> {
    let handed = self.handed.positional.iter().map(|ty| (self.call, ty));
    self.args.iter().copied().zip(&self.arg_tys).chain(handed)
  }

  /// Each keyword argument, written out or handed on, with its name and where it is.
  fn keyword_args(&self) -> impl Iterator<Item = (&str, ExprId, &Ty)> {
    let written = self
      .keywords
      .iter()
      .zip(&self.keyword_tys)
      .map(|((name, arg), ty)| (name.as_str(), *arg, ty));
    let handed = self
      .handed
      .keywords
      .iter()
      .map(|(name, ty)| (name.as_str(), self.call, ty));
    written.chain(handed)
  }
}

/// Why a call was not evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Skipped {
  /// The arguments do not fit, so the call fails before the body runs.
  Rejected,
  /// The body runs now, but was not followed: what it does is not known.
  NotRun,
  /// The call only creates a generator or coroutine. The body runs later, if at all.
  Deferred,
  /// There is no body to follow: the function is only declared, as in a stub.
  Declared,
  /// The body was not followed, and what it may do was done from its summary (see
  /// [`super::summary`]); what the summary says it may return is in `TyCheck::summarized`.
  Summarized,
  /// A budget ran out while a call that started from code not itself in a call was followed:
  /// that call is put back as it was before it started and handled whole, so nothing is done
  /// for this one.
  Unwinding,
}

impl Skipped {
  /// The body may run, or have run, without being followed, and nothing has been done for it
  /// yet: what it was handed may be kept or changed.
  fn unfollowed(self) -> bool {
    matches!(
      self,
      Skipped::NotRun | Skipped::Deferred | Skipped::Declared
    )
  }
}

/// Why a call that would have been followed was not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cut {
  /// A limit on calls inside one another, or a call that would repeat the one it is in.
  Limit,
  /// The budget of the call ran out while it was followed.
  RanOut,
  /// A budget had already run out: everything in progress is unwinding.
  Unwinding,
}

/// The argument given for a parameter.
type Bound = Option<(ExprId, Ty)>;

/// How a call's arguments fall on a function's parameters.
struct Binding {
  /// For each named parameter.
  params: Vec<Bound>,
  /// Positional arguments beyond the named parameters, which go to `*args`.
  extra_positional: Vec<Ty>,
  /// Keyword arguments that name no parameter, which go to `**kwargs`, with their names.
  extra_keywords: Vec<(String, Ty)>,
  /// The parameters with a default that may be given a value instead (see
  /// [`Handed::maybe_keywords`]).
  maybe: Vec<usize>,
  /// Keyword arguments that may be passed and name no parameter, for `**kwargs`.
  extra_maybe: Vec<(String, Ty)>,
  /// Positional arguments of a number not known, each of this type, for `*args` after
  /// `extra_positional` (see [`Handed::rest`]).
  rest: Option<Ty>,
}

/// The argument each parameter of a stub's signature is given, if any, counting those by position
/// first; or why the signature does not take the call.
type StubBinding = Result<Vec<Option<usize>>, (Rule, String)>;

/// The signatures of a builtin, each with how many of its parameters come before the arguments.
pub(super) type Signatures = std::rc::Rc<Vec<(&'static hir::FunctionDef, usize)>>;

/// `signatures`, those that take more first: what is said of a call none of them takes is why the
/// first does not.
fn widest_first(mut signatures: Vec<&'static hir::FunctionDef>, skips_first: bool) -> Signatures {
  signatures.sort_by_key(|def| std::cmp::Reverse(def.params.len()));
  let each: Vec<_> = signatures.into_iter().map(|def| (def, usize::from(skips_first))).collect();
  each.into()
}

/// The builtins that Python 2 lets be called in ways Python 3 does not: `items.sort(cmp)`,
/// `sorted(items, cmp)`, `text.translate(None, "chars")`.
const PY2_TAKES_MORE: &[&str] = &["builtins.list.sort", "builtins.sorted", "builtins.str.translate"];

/// Said of a revealed type that is what an annotation says rather than what was worked out.
pub const DECLARED_NOTE: &str =
  "declared: taken from a type annotation, which Python does not enforce";

/// Said instead where some attribute is taken to be what calling a class gives.
pub const GIVEN_REVEAL_NOTE: &str = "declared: taken from a type annotation, which Python does not enforce, or from what \
  the methods of a class give an attribute";

/// Said instead where some value came by way of what may have been replaced out of sight (see
/// `TyCheck::assign`).
pub const UNSEEN_REVEAL_NOTE: &str = "declared: taken from a type annotation, which Python does not enforce, or from a \
  method or class that code not followed may have changed";

/// What following one of several possible callees costs, in statements.
pub(super) const UNION_CALLEE_COST: u64 = 50;

/// Why a call through `self` found to fail in the function a decorator made of a method is a
/// warning: it is followed with an object only declared to be of the class.
const WRAPPER_NOTE: &str = "followed through what a decorator made of the method, with an object \
  taken to be of the class, which a subclass or what is set on the object may change";

/// Said of what a generator function requires of an argument.
const GENERATOR_NOTE: &str =
  "this fails when the generator is gone through: its body does not run until then";

/// Said of what a collection's elements do not have, when it may hold none.
const ELEMENT_NOTE: &str =
  "this fails only if it holds an element, and how many it holds is not known";

/// What a call made while another is being evaluated costs of that one's budget, in statements,
/// besides the statements it runs.
const NESTED_CALL_COST: u64 = 100;

/// How many things a callee may be for each to be called in turn.
pub(super) const MAX_UNION_CALLEES: usize = 8;

impl<'m> TyCheck<'m> {
  pub(super) fn infer_call(
    &mut self,
    call: ExprId,
    callee: ExprId,
    args: &'m [ExprId],
    keywords: &'m [(String, ExprId)],
    handed: Option<Unpacked<'m>>,
  ) -> Ty {
    self.note_patch(callee, args);
    if self.call_depth > 0 {
      return self.infer_call_here(call, callee, args, keywords, handed);
    }
    // The outermost call: what is found to fail inside it is reported here.
    let (ty, failures, may_fail) =
      self.as_outermost_call(|this| this.infer_call_here(call, callee, args, keywords, handed));
    let span = self.module.span(call);
    self.report_followed(
      span,
      failures,
      may_fail,
      &Followed {
        fails: "this call fails",
        may_fail: "this call may fail",
        how: "following the call",
      },
    );
    ty
  }

  /// Runs `work` as the outermost call being followed: what is found to fail inside it is
  /// handed back rather than reported, what is certain to fail apart from what fails on some
  /// paths only. The conditions around the call are set aside: they are counted on.
  pub(super) fn as_outermost_call<T>(
    &mut self,
    work: impl FnOnce(&mut Self) -> T,
  ) -> (T, Found, Found) {
    let may_fail_outside = std::mem::take(&mut self.call_may_fail);
    // A call in the arguments of another is outermost too, but the conditions around both
    // were set aside by the other: they are counted on.
    let depth = self.depth();
    let outside = (
      std::mem::take(&mut self.call_failures),
      std::mem::replace(&mut self.conditional, 0),
      std::mem::replace(&mut self.call_base, self.fn_stack.len()),
    );
    let outer_conditional = std::mem::replace(&mut self.outer_conditional, depth);
    let result = work(self);
    let failures = std::mem::replace(&mut self.call_failures, outside.0);
    let may_fail = std::mem::replace(&mut self.call_may_fail, may_fail_outside);
    self.conditional = outside.1;
    self.call_base = outside.2;
    self.outer_conditional = outer_conditional;
    (result, failures, may_fail)
  }

  /// Reports at `span` the first of what [`Self::as_outermost_call`] found to fail: an error
  /// if it is certain to, otherwise a warning.
  pub(super) fn report_followed(
    &mut self,
    span: TextRange,
    failures: Found,
    may_fail: Found,
    followed: &Followed,
  ) {
    if let Some((module, failure)) = failures.into_iter().next() {
      let file = (module != self.current).then(|| self.index.paths[module].clone());
      self.report(
        Diagnostic::new(
          Rule::FailingCall,
          format!("{}: {}", followed.fails, failure.message),
          span,
        )
        .with_label_in(file, failure.span, "raised here")
        .with_note(format!("found by {} ({})", followed.how, failure.rule)),
      );
    } else if let Some((module, failure)) = may_fail.into_iter().next() {
      // Fails on some paths through what is called, for these arguments: which paths are taken
      // is not known, so this is not proven.
      let file = (module != self.current).then(|| self.index.paths[module].clone());
      self.report(
        Diagnostic::new(
          Rule::MayFail,
          format!("{}: {}", followed.may_fail, failure.message),
          span,
        )
        .with_label_in(file, failure.span, "raised here, on some paths")
        .with_note(format!(
          "found by {} ({}); whether that path is taken is not known",
          followed.how, failure.rule
        )),
      );
    }
  }

  /// What `expr` holds, if it is a name, without evaluating anything.
  pub(super) fn peek_name(&self, expr: ExprId) -> Option<Ty> {
    if let Some(given) = self.given(expr) {
      return Some(given.ty.clone());
    }
    match &self.module.exprs[expr] {
      Expr::Name(name) => self.scope.lookup(name).cloned(),
      _ => None,
    }
  }

  /// [`Self::peek_name`], or for `name.attr`, what the object the variable holds has stored
  /// under `attr` itself, when its class does nothing when the attribute is read (peewee's
  /// `setattr(self.rel_model, ...)`), or what a module of the project the variable holds has
  /// under the name (django's `models.Model`). Nothing runs: what is found is only a guess at
  /// what inferring the expression gives.
  /// What `expr` holds, read without running anything (see [`Self::peek_held`]), a builtin
  /// class written by its own name included (`str`).
  pub(super) fn peek_value(&self, expr: ExprId) -> Option<Ty> {
    let module = self.module;
    if let Expr::Name(name) = &module.exprs[expr]
      && self.scope.lookup(name).is_none()
      && BUILTIN_CLASSES.contains(&name.as_str())
      && !module.bound_names.contains(name)
    {
      let class = self.stdlib.class_named("builtins", name)?;
      return Some(self.stdlib.value(class));
    }
    self.peek_held(expr)
  }

  pub(super) fn peek_held(&self, expr: ExprId) -> Option<Ty> {
    match &self.module.exprs[expr] {
      Expr::Attribute { object, attr } => {
        let held = self.peek_name(*object)?;
        // A module's own variable: reading it runs nothing, its `__getattr__` being asked only
        // for names it does not have. Not a name its class, `ModuleType`, answers.
        if let Ty::Module(name) = &held {
          if attr.starts_with("__") {
            return None;
          }
          let held = self.scope.module_variable(self.index.module(name)?, attr)?;
          return Some(held.without_absent().unwrap_or_else(|| held.clone()));
        }
        let Ty::Instance { class, attrs, .. } = self.load(&held) else {
          return None;
        };
        let info = &self.classes[class];
        // `__getattr__` is asked only for what is not stored: not this.
        if info.reads_hooked || self.bases_hidden(class) || self.scope.heap.is_declared(&held) {
          return None;
        }
        // Not something its class holds under the name that runs when read.
        if self.class_attribute(class, attr).is_some() {
          return None;
        }
        // Where it is not set, the read raises.
        let held = attrs.get(attr)?;
        Some(held.without_absent().unwrap_or_else(|| held.clone()))
      }
      _ => self.peek_name(expr),
    }
  }

  fn infer_call_here(
    &mut self,
    call: ExprId,
    callee: ExprId,
    args: &'m [ExprId],
    keywords: &'m [(String, ExprId)],
    handed: Option<Unpacked<'m>>,
  ) -> Ty {
    let module = self.module;
    // Arguments handed on are followed only into the project's own functions and classes;
    // anywhere else, the call is not modelled. `fallback` is it as it is then. Handing on
    // nothing is the call as it is written out, whatever is called. What is unpacked is
    // known only once the arguments are, after what is called.
    let (handed, fallback, spread) = match handed {
      Some(Unpacked::Handed(handed, fallback)) if !handed.is_empty() => {
        (handed, Some(Fallback::Expr(fallback)), None)
      }
      Some(Unpacked::Spread(spread, values)) => (
        Handed::default(),
        Some(Fallback::Values(values)),
        Some(spread),
      ),
      _ => (Handed::default(), None, None),
    };
    if let Some(fallback) = fallback {
      let builtin = matches!(&module.exprs[callee], Expr::Name(name)
        if self.scope.lookup(name).is_none()
          && !module.bound_names.contains(name)
          && !module.rebound_names.contains(name));
      if builtin {
        return self.fall_back(fallback, callee, None);
      }
    }

    // A builtin, unless the module gives the name another meaning somewhere: that may be
    // what it means by the time this runs.
    let mut builtin = None;
    if let Expr::Name(name) = &module.exprs[callee]
      && self.scope.lookup(name).is_none()
      && !module.bound_names.contains(name)
      && !module.rebound_names.contains(name)
    {
      if self.builtin_call_rejected(call, None, name, args, keywords) {
        return Ty::Error;
      }
      let refusing = self.refusing_none(&format!("builtins.{name}"), call, args, keywords);
      let outer = std::mem::replace(&mut self.refusing_none, refusing);
      let made = self.builtin_call(call, name, args, keywords);
      let refused = std::mem::replace(&mut self.refusing_none, outer).is_some_and(|refusing| refusing.refused);
      if refused {
        return Ty::Never;
      }
      if let Some(ty) = made {
        return ty;
      }
      builtin = Some(name);
    }

    // `collections.OrderedDict(...)` takes what `dict(...)` takes, and makes a dict of its own
    // class (Library Reference, `collections`).
    if fallback.is_none()
      && handed.is_empty()
      && args.len() <= 1
      && let Some(Ty::Stub(stub)) = self.peek_value(callee)
      && &*stub.name == "collections.OrderedDict"
    {
      self.infer_expr(callee);
      if let Some(made) = self.builtin_call(call, "dict", args, keywords) {
        if let Ty::Ref(object) = &made {
          let kind = super::DictKind {
            class: Some("collections.OrderedDict"),
            factory: None,
          };
          self.dict_kinds.insert(object.id, kind);
        }
        return made;
      }
    }

    // `C.mro()`, `C` a builtin class: its method resolution order, as Python has it (typeshed's
    // stubs give some of them bases they do not have, as `Sequence` for `str`).
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "mro"
      && args.is_empty()
      && keywords.is_empty()
      && fallback.is_none()
      && let Some(Ty::Stub(stub)) = self.peek_value(*object)
      && let Some(order) = builtin_mro(&stub.name)
    {
      self.infer_expr(*object);
      let classes: Vec<Ty> = order
        .iter()
        .filter_map(|name| self.stdlib.class_named("builtins", name))
        .map(|class| self.stdlib.value(class))
        .collect();
      if classes.len() == order.len() {
        return self.alloc(Ty::list_of(classes));
      }
    }
    // `meta(name, bases, namespace)` while a metaclass makes a class from `namespace`: the
    // class, made by `meta` instead (`six.with_metaclass`).
    if keywords.is_empty()
      && fallback.is_none()
      && !self.making_class.is_empty()
      && let Some(made) = self.remake_class(call, callee, args)
    {
      return made;
    }
    // `cls.mro()`, and `type.mro(cls)`: a new list of the classes in the order `cls.__mro__`
    // holds, which reading it changes nothing of (`type.mro`).
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "mro"
      && keywords.is_empty()
      && fallback.is_none()
      && let Some(class) = match args {
        [] => Some(*object),
        [class] if matches!(&module.exprs[*object], Expr::Name(name) if name == "type")
          && self.names_builtin(*object, "type") => Some(*class),
        _ => None,
      }
      && let Some(Ty::Class { id, .. }) = self.peek_held(class)
      && (!args.is_empty() || self.class_attribute(id, "mro").is_none())
      && let Some(order) = self.class_order(id)
    {
      self.infer_expr(*object);
      for arg in args {
        self.infer_expr(*arg);
      }
      return self.alloc(Ty::list_of(order));
    }
    // `type.__new__(cls, name, bases, namespace)` while a metaclass that is followed makes
    // a class.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "__new__"
      && !self.making_class.is_empty()
      && let Some(made) = self.type_new(Some(*object), args)
    {
      return made;
    }
    // `type.__new__` kept in a variable first (`super_new = super(M, cls).__new__`), called.
    if let Expr::Name(_) = &module.exprs[callee]
      && keywords.is_empty()
      && fallback.is_none()
      && let Some(Ty::Stub(stub)) = self.peek_name(callee)
      && &*stub.name == "builtins.type.__new__"
      && let Some(made) = match self.making_class.is_empty() {
        true => self.type_new_outside(None, args),
        false => self.type_new(None, args),
      }
    {
      self.infer_expr(callee);
      return made;
    }
    // `type.__new__(M, name, bases, namespace)` anywhere else: the class `type` makes, of
    // metaclass `M` (`six.with_metaclass`).
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "__new__"
      && self.making_class.is_empty()
      && let Some(made) = self.type_new_outside(Some(*object), args)
    {
      return made;
    }
    // `f.cache_clear()`, `f.cache_info()` and `f.cache_parameters()` on a function `lru_cache`
    // wraps (Library Reference, `functools.lru_cache`): they touch only the cache, and call
    // nothing. What the cache answered before is kept as what a call may give: clearing it on
    // one path is not clearing it on all.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && matches!(attr.as_str(), "cache_clear" | "cache_info" | "cache_parameters")
      && args.is_empty()
      && keywords.is_empty()
      && fallback.is_none()
      && let Some(given) = self.cache_method(*object, attr)
    {
      return given;
    }
    // `super(C, self).__get__(instance, owner)`, `self` an object built on `classmethod` or
    // `staticmethod` and no class after `C` in its order defining `__get__`: the builtin's.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "__get__"
      && keywords.is_empty()
      && fallback.is_none()
      && matches!(args, [_] | [_, _])
      && matches!(&module.exprs[*object], Expr::Call { callee, .. } if self.names_builtin(*callee, "super"))
      && let Some(got) = self.super_builtin_get(*object, args)
    {
      return got;
    }
    // `cls.__new__(cls)`: an object of `cls` with nothing set on it, if `object.__new__` is
    // what is called.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "__new__"
      && let [made] = args
      && keywords.is_empty()
      && fallback.is_none()
      && let Some(instance) = self.object_new(*object, *made)
    {
      return instance;
    }

    // `sys.modules.get(name)`: what it gives out of `sys.modules`, or puts in.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && self.is_sys_modules(*object)
    {
      self.sys_modules_method(attr, args);
    }

    // For `receiver.method(...)`, look at the receiver before deciding what the method is.
    let mut receiver = None;
    let callee_ty = match &module.exprs[callee] {
      Expr::Attribute { object, attr } => {
        let object_ty = match attr.as_str() {
          "items" | "keys" | "values" | "get" | "copy" if self.given(*object).is_none() => self.read_only(*object),
          _ => self.infer_expr(*object),
        };
        // `None` has no such method: where the receiver is `None`, the call raises
        // `AttributeError` and the path goes no further. Where it goes on, it is the rest.
        let object_ty = match object_ty {
          Ty::Union(members) if !super::is_dunder(attr) && members.contains(&Ty::None) => {
            Ty::union(members.into_iter().filter(|member| *member != Ty::None))
          }
          object_ty => object_ty,
        };
        if fallback.is_none() && self.builtin_call_rejected(call, Some(&object_ty), attr, args, keywords) {
          return Ty::Error;
        }
        // What `functools.lru_cache` gives a function to manage its cache: nothing of the
        // project's runs.
        if let Ty::Function { id, .. } = &object_ty
          && self.functions[*id].cached
          && matches!(attr.as_str(), "cache_clear" | "cache_info" | "cache_parameters")
        {
          for arg in args {
            self.infer_expr(*arg);
          }
          return match attr.as_str() {
            "cache_clear" => Ty::None,
            _ => Ty::External,
          };
        }
        // `object.__setattr__(obj, name, value)` and `object.__delattr__(obj, name)`, or the
        // same reached by `super()` past every class that defines its own: the assignment or
        // deletion as the default does it, past any hook the object's class has (3.3.2).
        if matches!(attr.as_str(), "__setattr__" | "__delattr__")
          && keywords.is_empty()
          && fallback.is_none()
          && let Some(bound) = match &object_ty {
            _ if self.names_builtin(*object, "object") => Some(None),
            Ty::Stub(stub) if &*stub.name == "builtins.object" => Some(None),
            Ty::Super { class, receiver } if self.super_reaches_object(*class, receiver, attr) => {
              Some(Some((**receiver).clone()))
            }
            _ => None,
          }
          // Given what it takes: otherwise it raises `TypeError`, as its stub says.
          && args.len() == usize::from(attr == "__setattr__") + 1 + usize::from(bound.is_none())
        {
          let arg_tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();
          let (object_expr, object, rest) = match bound {
            None => match arg_tys.split_first() {
              Some((object, rest)) => (args.first().copied(), object.clone(), rest.to_vec()),
              None => return Ty::External,
            },
            Some(receiver) => (None, receiver, arg_tys),
          };
          let setting = attr == "__setattr__";
          match (setting, rest.as_slice()) {
            (true, [name, value]) if let Ty::Str(Some(name)) = self.load(name) => {
              self.default_assign(object_expr, &object, &name, value.clone());
              return Ty::None;
            }
            (false, [name]) if let Ty::Str(Some(name)) = self.load(name) => {
              self.delete_attribute_as(object_expr, &object, &name, true);
              return Ty::None;
            }
            _ => {
              self.note_given_unseen_names(&object);
              self.escape(&object);
              for value in &rest {
                self.escape(value);
              }
              return Ty::External;
            }
          }
        }
        // A method of `dict`, called on an object of a class that inherits from it and does not
        // define the method itself: called on the dict the object holds. That dict is reached
        // through the object, not through what the call is written on.
        let (object_ty, place) = match self.held_dict_for(&object_ty, attr) {
          Some(held) => (held, call),
          None => (object_ty, *object),
        };
        if let Some(fallback) = fallback
          && (object_ty.is_collection()
            || matches!(object_ty, Ty::Tuple(_))
            || matches!(&object_ty, Ty::Union(members)
              if members.iter().all(|member| member.is_collection() || matches!(member, Ty::Tuple(_)))))
        {
          return self.fall_back(fallback, callee, Some((Ty::External, Some((place, object_ty)))));
        }
        // A method of a module's namespace (`globals().update(...)`).
        if let Ty::Namespace(name) = &object_ty {
          let name = name.clone();
          let arg_tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();
          let keyword_tys: Vec<(String, Ty)> = keywords
            .iter()
            .map(|(keyword, value)| (keyword.clone(), self.infer_expr(*value)))
            .collect();
          return self.namespace_method(&name, attr, &arg_tys, &keyword_tys);
        }
        // One of a few lists, sets, dicts or tuples (peewee's `model._meta.refs.items()` for a
        // model that is one of several): the method is called on each from the same state,
        // what each gives is joined, and so is what each may have changed, since any of them
        // is the one called.
        if keywords.is_empty()
          && let Ty::Union(members) = &object_ty
          && members.len() <= MAX_UNION_CALLEES
          && members
            .iter()
            .all(|member| member.is_collection() || matches!(member, Ty::Tuple(_)))
        {
          let mut members = members.clone();
          let arg_tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();
          // Taking an item out of an empty one raises: where it is that one, the path ends.
          if members.iter().any(|member| !self.takes_from_nothing(member, attr, arg_tys.len())) {
            members.make_mut().retain(|member| !self.takes_from_nothing(member, attr, arg_tys.len()));
          }
          self.note_size_change(*object, &object_ty, attr, &arg_tys, args, self.module.span(callee));
          let before = self.scope.clone();
          let mut results = Vec::new();
          let mut states = Vec::new();
          for member in &members {
            self.scope = before.clone();
            let result = self
              .as_one_of_several(|this| this.infer_collection_method(place, member, attr, &arg_tys))
              .unwrap_or(Ty::External);
            results.push(result);
            states.push(std::mem::replace(&mut self.scope, before.clone()));
          }
          let mut states = states.into_iter();
          if let Some(first) = states.next() {
            self.scope = first;
          }
          for state in states {
            self.scope.merge_as(state, Cause::Ordinary(self.depth()));
          }
          self.scope.leave_conditions(self.depth());
          return Ty::union(results);
        }
        if object_ty.is_collection() || matches!(object_ty, Ty::Tuple(_)) {
          let arg_tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();
          let keyword_tys: Vec<Ty> = keywords
            .iter()
            .map(|(_, keyword)| self.infer_expr(*keyword))
            .collect();
          // `sort(key=f)` calls `f` with each element and changes nothing about what the list
          // holds. Any other keyword argument is one we do not model: the method may keep it,
          // and is treated as one we do not know.
          let sorting =
            attr == "sort" && keywords.iter().all(|(k, _)| k == "key" || k == "reverse");
          // `d.update(other, name=value)`: `other`, then each keyword under its name.
          let updating = attr == "update"
            && !keywords.is_empty()
            && args.len() <= 1
            && matches!(self.load(&object_ty), Ty::Dict { .. });
          let method = if keywords.is_empty() || sorting || updating {
            attr.as_str()
          } else {
            "<with keywords>"
          };
          for ((keyword, _), ty) in keywords.iter().zip(&keyword_tys) {
            if sorting && keyword == "key" {
              let elements = if known_empty(&self.load(&object_ty)) {
                Ty::Never
              } else {
                self.elements_of(&object_ty)
              };
              self.call_key(ty, elements);
            } else if !sorting && !updating {
              self.escape(ty);
            }
          }
          let span = self.module.span(callee);
          if let Some(answered) = self.report_stub_lacks(&object_ty, attr, span) {
            self.escape(&object_ty);
            return answered;
          }
          let goes_through = match self.load(&object_ty) {
            Ty::List(..) => method == "extend",
            Ty::Set(..) => SET_METHODS_OF_ITERABLES.contains(&method),
            _ => false,
          };
          if goes_through && args.iter().zip(&arg_tys).any(|(arg, ty)| self.cannot_go_through(*arg, ty)) {
            return Ty::Never;
          }
          self.note_size_change(*object, &object_ty, method, &arg_tys, args, span);
          if updating {
            if let [other] = arg_tys.as_slice() {
              self.infer_collection_method(place, &object_ty, "update", std::slice::from_ref(other));
            }
            let mut named = crate::ty::Entries::default();
            for ((keyword, _), ty) in keywords.iter().zip(keyword_tys) {
              let entry = crate::ty::Entry {
                value: ty,
                present: true,
              };
              if let Some(key) = crate::ty::Key::of(&Ty::Str(Some(keyword.clone().into()))) {
                named.insert(key, entry);
              }
            }
            return self
              .infer_collection_method(place, &object_ty, "update", &[Ty::dict_of(named)])
              .unwrap_or(Ty::External);
          }
          return self
            .infer_collection_method(place, &object_ty, method, &arg_tys)
            .unwrap_or(Ty::External);
        }
        let ty = self.infer_attribute(callee, *object, &object_ty, attr);
        receiver = Some((*object, object_ty));
        ty
      }
      // A builtin class called by its own name, in a way not modelled above: code not
      // followed, as before such a class was a value (`dict(changed=False)` is not taken from
      // typeshed's stub, which describes Python 3's `dict` alone; `property(..., doc=...)`
      // makes a descriptor, not what the stub's `__init__` says).
      Expr::Name(name)
        if (BUILTIN_CLASSES.contains(&name.as_str()) || self.stdlib.class_named("builtins", name).is_some())
          && self.scope.lookup(name).is_none()
          && !module.bound_names.contains(name) =>
      {
        self.check_bound(name, callee, "read");
        Ty::External
      }
      // What it gives is a file, of the kind its mode says.
      Expr::Name(name)
        if name == "open"
          && !self.on_python2()
          && self.scope.lookup(name).is_none()
          && !module.bound_names.contains(name)
          && let Some(open) = self.stdlib.item("builtins", name) =>
      {
        self.check_bound(name, callee, "read");
        self.stdlib.value(open)
      }
      // `C[int](...)` calls `C`.
      Expr::Subscript { .. } => match self.subscripted_class(callee) {
        Some((_, class)) => class,
        None => self.infer_expr(callee),
      },
      _ => self.infer_expr(callee),
    };
    let callee_relied = self.relied_on_declared.get();
    // `functools.partial` keeps what is handed to it, when that is certain.
    let partial_made = matches!(&callee_ty, Ty::Stub(stub) if &*stub.name == "functools.partial")
      && handed.maybe_keywords.is_empty()
      && handed.rest.is_none();
    if let Some(fallback) = fallback
      && !partial_made
      && !self.follows_handed(&callee_ty)
    {
      if let Some(spread) = spread {
        self.check_written_out(&callee_ty, callee_relied, call, spread);
        self.queue_written_out(call, callee, spread);
      }
      return self.fall_back(fallback, callee, Some((callee_ty, receiver)));
    }
    let handing_on = fallback.is_some();

    let (arg_tys, keyword_tys, handed) = match spread {
      None => (
        args.iter().map(|arg| self.infer_expr(*arg)).collect(),
        keywords
          .iter()
          .map(|(_, keyword)| self.infer_expr(*keyword))
          .collect(),
        handed,
      ),
      Some(spread) => match self.spread_arguments(spread) {
        Ok(evaluated) => evaluated,
        // Something unpacked is not known: what it holds, or how many. What is written out
        // fails all the same where it does whatever that is.
        Err(values) => {
          self.check_written_out(&callee_ty, callee_relied, call, spread);
          return self.call_unknown(&callee_ty, receiver, &values);
        }
      },
    };
    let call_args = CallArgs {
      call,
      args,
      arg_tys,
      keywords,
      keyword_tys,
      handed,
    };
    self.callee_relied = callee_relied;
    if let Some(builtin) = builtin
      && self.none_refused(&format!("builtins.{builtin}"), &call_args)
    {
      return Ty::Never;
    }
    // A method called through `self` is checked as the class defines it, whatever reading
    // it gave here: `self` remembers a method it was asked for, in a loop's second pass or a
    // later call.
    if !handing_on && matches!(callee_ty.undeclared().0, Ty::External)
      || !handing_on && self.calls_itself(&callee_ty)
      || !handing_on
        && matches!(&module.exprs[callee], Expr::Attribute { object, .. } if matches!(&module.exprs[*object], Expr::Name(name) if name == "self"))
    {
      let arg_tys: Vec<Ty> = call_args.arg_tys.iter().map(|ty| self.show(ty)).collect();
      let keyword_tys = call_args
        .keyword_tys
        .iter()
        .map(|ty| self.show(ty))
        .collect();
      self.note_late_call(call, callee, args, arg_tys, keywords, keyword_tys);
    }

    // Calling a parameter, or a method of one, requires it to be callable this way.
    let called = match &module.exprs[callee] {
      Expr::Name(name) => Some((name, CALL)),
      Expr::Attribute { object, attr } => match &module.exprs[*object] {
        // Not a method called by its `__dunder__` name; see `infer_attribute`.
        Expr::Name(name) if !super::is_dunder(attr) => Some((name, attr.as_str())),
        _ => None,
      },
      _ => None,
    };
    if let Some((name, attr)) = called
      && !handing_on
      && self.scope.is_open_param(name)
    {
      let shape = Ty::Callable {
        params: Some(
          call_args
            .arg_tys
            .iter()
            .map(|ty| argument_shape(&self.show(ty)))
            .collect(),
        ),
        keywords: keywords.iter().map(|(name, _)| name.into()).collect(),
        ret: Box::new(Ty::External),
      };
      self.scope.constrain_param_as(name, attr, shape);
    }
    // `self.method(...)` in a method, or in a function or lambda nested in one: the object is
    // an instance of the class, so the method is the class's. Which one that is, is known once
    // the class body is complete.
    // So is one called through `super()`, which looks past the class.
    let (called_on_self, above) = match self.named_in_super(callee) {
      Some((name, attr)) => (Some((name, attr)), true),
      None => (called, false),
    };
    if let Some((name, attr)) = called_on_self
      && attr != CALL
      && !handing_on
      && self.call_depth == 0
      && self.quiet == 0
      && let Some((method, class)) = self.method_of_self(name)
    {
      self.self_calls.push(SelfCall {
        above,
        class,
        method,
        module: self.current,
        call,
        attr: attr.to_string(),
        args,
        arg_tys: call_args.arg_tys.iter().map(|ty| self.show(ty)).collect(),
        keywords,
        keyword_tys: call_args
          .keyword_tys
          .iter()
          .map(|ty| self.show(ty))
          .collect(),
        spread: None,
      });
    }

    // A parameter of ours handed to code that may set attributes on it: what we read from it
    // afterwards is not something our caller has to provide.
    let pure = matches!(
      &module.exprs[callee],
      Expr::Name(name) if super::library::builtins::PURE_BUILTINS.contains(&name.as_str()) && self.scope.lookup(name).is_none()
    );
    let may_mutate = match &callee_ty {
      Ty::Function { id, .. } => self.functions[*id].mutates.contains(&true),
      Ty::BoundMethod { function, .. } => match &**function {
        Ty::Function { id, .. } => self.functions[*id].mutates.contains(&true),
        _ => true,
      },
      _ => !pure,
    };
    if may_mutate {
      for arg in args.iter().chain(keywords.iter().map(|(_, arg)| arg)) {
        if let Expr::Name(name) = &module.exprs[*arg] {
          self.note_mutated(name);
        }
      }
    }
    // So may any method called on it.
    if let Some((receiver, _)) = &receiver
      && let Expr::Name(name) = &module.exprs[*receiver]
    {
      self.note_mutated(name);
    }

    // `super().__init__()` reaching `object`'s, which does nothing, or another of its methods, none
    // of which changes the object. With arguments, Python 3 raises and Python 2 only warns: that is
    // left as a call not followed.
    if let Expr::Attribute { attr, .. } = &module.exprs[callee]
      && let Some((_, Ty::Super { class, receiver })) = &receiver
      && call_args.is_empty()
      && self.reaches_object(*class, receiver, attr)
    {
      return match attr.as_str() {
        "__init__" | "__init_subclass__" => Ty::None,
        "__repr__" | "__str__" => Ty::Str(None),
        "__hash__" | "__sizeof__" => Ty::Int(None),
        _ => Ty::External,
      };
    }

    // Calling itself in its own body: checked once the body is, as it was before its name was
    // bound there.
    let callee_ty = match self.calls_itself(&callee_ty) {
      true => Ty::External,
      false => callee_ty,
    };
    // An attribute that may not be there (one of the values a class was given under names not
    // known, say): where it is not, reading it raised, and nothing was called.
    let callee_ty = match callee_ty.without_absent() {
      Some(Ty::Never) | None => callee_ty,
      Some(present) => present,
    };
    // A method read earlier from an object that may have something else in its place: so may
    // what is called here (see `TyCheck::assign`).
    let callee_ty = match callee_ty {
      Ty::Declared(held) if matches!(*held, Ty::Function { .. } | Ty::BoundMethod { .. }) => {
        self.relied_on_unseen.set(Some(super::PERHAPS_HIDDEN_NOTE));
        *held
      }
      callee_ty => callee_ty,
    };
    // `super().__init__(...)` reaching a base from outside the project that sets nothing of
    // the object's but what it says (`unittest.TestCase`, `threading.local`): what it is
    // given goes there, and the object is as it was.
    if let Expr::Attribute { attr, .. } = &module.exprs[callee]
      && attr == "__init__"
      && let Some((_, Ty::Super { class, receiver })) = &receiver
      && self.reaches_plain_base(*class, receiver)
    {
      self.escape_args(&call_args);
      return Ty::None;
    }
    // `cls(...)`, `cls` the class a method is called on or one that inherits from it: an object of
    // it, whatever else that has.
    if let Some(held) = self.perhaps_inheriting(&callee_ty) {
      self.relied_on_declared.set(true);
      let made = self.dispatch_call(callee, held.clone(), &receiver, pure, &call_args);
      return match made {
        Ty::Never | Ty::Error | Ty::External => made,
        _ => match super::usable(self.object_declared_of(held)) {
          Some(object) => self.declared_value(&object),
          None => Ty::External,
        },
      };
    }
    // Another method may be in its place, which gives anything. A coroutine is left as it is, for
    // what is said of one dropped; what awaiting it gives comes through here, or is kept first
    // (see `TyCheck::assign`).
    let perhaps_hidden = self.relied_on_unseen.get() == Some(super::PERHAPS_HIDDEN_NOTE);
    let given = self.dispatch_call(callee, callee_ty, &receiver, pure, &call_args);
    match perhaps_hidden && !given.is_coroutine() {
      true => given.join(&Ty::External),
      false => given,
    }
  }

  /// Whether `__init__` after `class`, for an object `receiver`, is that of a base from outside
  /// the project that does nothing to how its subclasses' objects are read: no class of the
  /// project after `class` defines one, and its only bases from outside are such.
  fn reaches_plain_base(&self, class: ClassId, receiver: &Ty) -> bool {
    let Some(actual) = self.class_of(receiver) else {
      return false;
    };
    let info = &self.classes[actual];
    info.plainly_outside
      && info.mro.contains(&class)
      && info
        .mro
        .iter()
        .skip_while(|member| **member != class)
        .skip(1)
        .all(|member| !self.classes[*member].attrs.contains_key("__init__"))
  }

  /// Whether `super(class, receiver).attr` is what `object` has: every class the receiver's
  /// is made of is the project's and unchanged, and none after `class` defines `attr`.
  fn reaches_object(&self, class: ClassId, receiver: &Ty, attr: &str) -> bool {
    let Some(actual) = self.class_of(receiver) else {
      return false;
    };
    let mro = &self.classes[actual].mro;
    let unchanged = mro.iter().all(|member| {
      let info = &self.classes[*member];
      !info.outside && !info.replaced && !info.handed_on && !info.opaque
    });
    unchanged
      && mro.contains(&class)
      && mro
        .iter()
        .skip_while(|member| **member != class)
        .skip(1)
        .all(|member| !self.classes[*member].attrs.contains_key(attr))
  }

  /// Calls a value of type `callee_ty` with arguments already inferred. `receiver` is the
  /// expression a method was looked up on, and its type.
  /// Calls function `id`, wrapped by `functools.lru_cache` or `functools.cache`. The wrapper
  /// keeps what each call gave under its arguments: a call with arguments equal to an earlier
  /// call's may give what that call gave, without the body running (the call is the earlier
  /// one's answer, or the body's, as the cache still has it or not); with arguments unlike any
  /// earlier call's, the body runs. Arguments are told apart only where their values say they
  /// are unequal (see `TyCheck::matches_member`).
  fn call_cached(
    &mut self,
    id: usize,
    callee: ExprId,
    uncached: Ty,
    receiver: &Option<(ExprId, Ty)>,
    pure: bool,
    call_args: &CallArgs<'_>,
  ) -> Ty {
    /// How many argument lists are told apart; past that, every later call may be answered
    /// with what any earlier one gave.
    const KEPT: usize = 16;
    let key: Option<Vec<Ty>> = (call_args.handed.is_empty()).then(|| {
      receiver
        .iter()
        .map(|(_, ty)| ty.clone())
        .chain(call_args.arg_tys.iter().cloned())
        .chain(call_args.keywords.iter().map(|(name, _)| Ty::Str(Some(name.clone().into()))))
        .chain(call_args.keyword_tys.iter().cloned())
        .map(|ty| self.scope.heap.detach(&ty))
        .collect()
    });
    let earlier = std::mem::take(&mut self.functions[id].cached_results);
    let mut answers = Vec::new();
    for (earlier_key, result) in &earlier {
      let apart = match (&key, earlier_key) {
        (Some(key), Some(earlier_key)) => {
          key.len() != earlier_key.len()
            || key
              .iter()
              .zip(earlier_key)
              .any(|(a, b)| self.matches_member(a, b) == Some(false))
        }
        _ => false,
      };
      if !apart {
        answers.push(result.clone());
      }
    }
    self.functions[id].cached_results = earlier;
    let given = if answers.is_empty() {
      self.functions[id].cached = false;
      let given = self.dispatch_call(callee, uncached, receiver, pure, call_args);
      self.functions[id].cached = true;
      given
    } else {
      let before = self.scope.clone();
      self.functions[id].cached = false;
      let given = self.dispatch_call(callee, uncached, receiver, pure, call_args);
      self.functions[id].cached = true;
      self.scope.merge_as(before, Cause::Ordinary(self.depth()));
      self.scope.leave_conditions(self.depth());
      given
    };
    let kept = self.scope.heap.detach(&given);
    let results = &mut self.functions[id].cached_results;
    if results.len() < KEPT {
      results.push((key, kept));
    } else {
      let all = Ty::union(results.drain(..).map(|(_, result)| result).chain([kept]));
      results.push((None, all));
    }
    answers.push(given);
    Ty::union(answers)
  }

  fn dispatch_call(
    &mut self,
    callee: ExprId,
    callee_ty: Ty,
    receiver: &Option<(ExprId, Ty)>,
    pure: bool,
    call_args: &CallArgs<'_>,
  ) -> Ty {
    let module = self.module;
    // So is a static or class method read through such an object (3.3.2.2): a subclass may
    // define another.
    if let Some((_, object)) = receiver
      && self.scope.heap.is_of_declared_class(object)
      && let Expr::Attribute { attr, .. } = &module.exprs[callee]
      && let Some(class) = self.class_of(object)
      && let Some(Ty::Descriptor(kind @ (DescriptorKind::Static | DescriptorKind::Class), function)) =
        self.class_attribute_through(class, attr, true).cloned()
      && let Ty::Function { id, .. } = *function
    {
      let skip = usize::from(kind == DescriptorKind::Class);
      return self.call_through_declared(object, id, skip, false, call_args);
    }
    match callee_ty {
      Ty::Made(stub, made_with) if &*stub.name == "functools.partial" => {
        self.call_partial(callee, *made_with, pure, call_args)
      }
      // A coroutine, awaited (see `TyCheck::await_value`): its body runs. Called, it raises.
      Ty::Made(_, ref made_with) if callee_ty.is_coroutine() => {
        match self.awaited_call == Some((self.current, call_args.call)) {
          true => self.run_coroutine(callee, &callee_ty, made_with, call_args),
          false => Ty::External,
        }
      }
      // What a library function made, called: what the library declares.
      Ty::Made(stub, made_with) => {
        let Ty::Tuple(made_with) = *made_with else {
          unreachable!("made with a tuple of arguments")
        };
        let plain = call_args.keyword_tys.is_empty() && call_args.handed.is_empty();
        match plain.then(|| self.library_applied(&stub.name, &made_with, &call_args.arg_tys)).flatten() {
          Some(given) => given,
          None => {
            self.may_raise_anything();
            self.escape(&Ty::Tuple(made_with));
            for arg in call_args.arg_tys.iter().chain(&call_args.keyword_tys) {
              self.escape(arg);
            }
            Ty::External
          }
        }
      }
      // A function wrapped by `functools.lru_cache`: the call may be answered from the
      // cache, without the body running, with what an earlier call gave.
      Ty::Function {
        id,
        params,
        ret,
        dict,
      } if self.functions[id].cached => {
        let uncached = Ty::Function {
          id,
          params,
          ret,
          dict,
        };
        self.call_cached(id, callee, uncached, receiver, pure, call_args)
      }
      Ty::Function { id, params, ret, dict } => {
        let name = self.def(id).name.clone();
        match self.call_function(&name, id, &params, None, call_args) {
          Ok((ret, _)) => ret,
          Err(Skipped::Deferred) if self.def(id).is_coroutine => {
            let function = Ty::Function { id, params, ret, dict };
            self.make_coroutine(id, function, call_args)
          }
          Err(skipped) => {
            if skipped.unfollowed() {
              let because = self.skipped_because;
              crate::heap::giving_up_because(
                || format!("the call of `{name}` was not followed ({because})"),
                || {
                  self.unevaluated(id, skipped);
                  self.escape_args(call_args);
                },
              );
            }
            let ret = self.inferred_result(id, &ret);
            self.unfollowed_result(id, &ret)
          }
        }
      }
      // A method of `str` called on a string written out: what it gives, where every piece
      // is known (see `strings`).
      Ty::Stub(stub)
        if let Some(name) = stub.name.strip_prefix("builtins.str.")
          && call_args.handed.is_empty()
          && let Some((_, held)) = receiver
          && !self.scope.heap.is_declared(held)
          && let Ty::Str(Some(value)) = self.load(held)
          && let Some(folded) = {
            let keywords: Vec<(String, Ty)> = call_args
              .keywords
              .iter()
              .zip(&call_args.keyword_tys)
              .map(|((keyword, _), ty)| (keyword.clone(), ty.clone()))
              .collect();
            let span = self.module.span(call_args.call);
            self.fold_str_method(&value, name, &call_args.arg_tys, &keywords, span)
          } =>
      {
        folded
      }
      // `startswith` and `endswith` of a string whose start or end is known, given a string
      // written out: known where what is known of it says.
      Ty::Stub(stub)
        if let Some(name @ ("startswith" | "endswith")) = stub.name.strip_prefix("builtins.str.")
          && call_args.handed.is_empty()
          && call_args.keywords.is_empty()
          && let Some((_, held)) = receiver
          && let Ty::StrAround(around) = self.load(held)
          && let [Ty::Str(Some(affix))] = call_args.arg_tys.as_slice()
          && let Some(answer) = match name {
            "startswith" if around.start.starts_with(affix.as_str()) => Some(true),
            "startswith" if !affix.starts_with(around.start.as_str()) => Some(false),
            "endswith" if around.end.ends_with(affix.as_str()) => Some(true),
            "endswith" if !affix.ends_with(around.end.as_str()) => Some(false),
            _ => None,
          } =>
      {
        Ty::Bool(Some(answer))
      }
      // `"...".format(...)` with values not known: a string that starts and ends with the
      // text written out before the first field and after the last.
      Ty::Stub(stub)
        if &*stub.name == "builtins.str.format"
          && let Some((_, held)) = receiver
          && !self.scope.heap.is_declared(held)
          && let Ty::Str(Some(value)) = self.load(held) =>
      {
        // Whatever the values give, `str.format` puts that text around them.
        let made = self.call_stub(&stub, call_args);
        let plain = match self.load(&made) {
          Ty::Declared(inner) => *inner,
          other => other,
        };
        match (plain, super::strings::format_ends(&value)) {
          (Ty::Str(None), Some((start, end))) => Ty::str_around(start, end),
          _ => made,
        }
      }
      // `threading.local()`: an object of the class it is held as, which, like `object`, takes
      // no arguments.
      Ty::Stub(stub)
        if self.library_base(&stub.name) == Some(super::library::Base::ThreadLocal) =>
      {
        let id = self.library_class(&stub);
        let name = self.classes[id].name.clone();
        self.instantiate(id, name, call_args)
      }
      // `coroutine.close()` before it has been awaited: its body never runs.
      Ty::Stub(stub)
        if &*stub.name == "types.CoroutineType.close"
          && call_args.is_empty()
          && let Some((_, Ty::Made(_, made_with))) = receiver
          && let Ty::Tuple(parts) = &**made_with
          && let [_, used] = parts.as_slice()
          && !self.stands_for_several(used) =>
      {
        self.use_up(used);
        Ty::None
      }
      Ty::Stub(stub) => self.call_stub(&stub, call_args),
      // What the method does to the instance is seen by everything that refers to it.
      Ty::BoundMethod {
        receiver: self_ty,
        function,
      } => {
        let Ty::Function { id, params, ret, dict } = *function else {
          return Ty::External;
        };
        if self.scope.heap.is_of_declared_class(&self_ty) {
          return self.call_through_declared(&self_ty, id, 1, true, call_args);
        }
        let def = self.def(id);
        let coroutine_of = def.is_coroutine.then(|| self_ty.clone());
        match self.call_function(&def.name, id, &params, Some(*self_ty), call_args) {
          Ok((ret, _)) => ret,
          Err(Skipped::Deferred) if let Some(receiver) = coroutine_of => {
            let function = Box::new(Ty::Function { id, params, ret, dict });
            self.make_coroutine(id, Ty::BoundMethod { receiver, function }, call_args)
          }
          Err(skipped) => {
            if skipped.unfollowed() {
              let because = self.skipped_because;
              let name = self.def(id).name.clone();
              crate::heap::giving_up_because(
                || format!("the call of `{name}` was not followed ({because})"),
                || {
                  self.unevaluated(id, skipped);
                  self.escape_args(call_args);
                  if let Some((receiver, receiver_ty)) = receiver {
                    self.escape_expr(*receiver, receiver_ty);
                  }
                },
              );
            }
            let ret = self.inferred_result(id, &ret);
            self.unfollowed_result(id, &ret)
          }
        }
      }
      Ty::Class { id, name } => self.instantiate(id, name.to_string(), call_args),
      // An instance is called through its class's `__call__`.
      Ty::Ref(_) if self.is_callable(&callee_ty) == Some(true) => {
        match self.lookup_attribute(&callee_ty, CALL) {
          Some(method @ Ty::BoundMethod { .. }) => {
            let called_on = Some((callee, callee_ty));
            self.dispatch_call(callee, method, &called_on, pure, call_args)
          }
          // Something other than a plain method under that name.
          _ => {
            self.may_raise_anything();
            crate::heap::giving_up_for("handed to an object's `__call__`, which is not a plain method", || {
              self.escape_args(call_args);
              self.escape_expr(callee, &callee_ty);
            });
            Ty::External
          }
        }
      }
      // A method of the object it is read from, or something not known (`either.method()`,
      // `either` not known but for one object it may be): called as something not known, the
      // object and the arguments are handed to code not followed, which may do all the method
      // does with them and more. Following the method as well would say nothing further.
      Ty::Union(mut members)
        if members.last() == Some(&Ty::External)
          && members
            .iter()
            .any(|member| self.method_of_receiver(member, receiver.as_ref()))
          && !self.calls_own_value(callee, receiver.as_ref()) =>
      {
        members.make_mut().retain(|member| !self.method_of_receiver(member, receiver.as_ref()));
        let rest = Ty::union(members);
        self.dispatch_call(callee, rest, receiver, pure, call_args)
      }
      // It may be any of several things. Each is called from the state as it is now, and what
      // each leaves behind is joined; an error only some of them would give is not reported.
      // Too many to follow each: it is a call to something unknown.
      Ty::Union(members) if members.len() > MAX_UNION_CALLEES => {
        self.may_raise_anything();
        crate::heap::giving_up_for("handed to what is called here, one of too many to follow each", || {
          self.escape_args(call_args);
          if let Some((receiver, receiver_ty)) = receiver {
            self.escape_expr(*receiver, receiver_ty);
          }
        });
        // A class among them is called, not handed on: what runs is what makes an object of
        // it, with arguments not known. Anything else may be handed anything.
        let (classes, others): (Vec<Ty>, Vec<Ty>) = members
          .into_iter()
          .partition(|member| matches!(member, Ty::Class { .. }));
        for class in classes {
          let Ty::Class { id, .. } = class else {
            continue;
          };
          for hook in ["__new__", "__init__"] {
            if let Some(Ty::Function { id: hook, .. }) = self.class_attribute(id, hook) {
              let hook = *hook;
              self.run_unseen(hook);
            }
          }
        }
        self.escape(&Ty::union(others));
        Ty::External
      }
      Ty::Union(members) => {
        // A method that alternatives each have from the same definition runs once, for
        // whichever of them it is.
        let members = self.merge_shared_methods(members.into_vec());
        if let [only] = members.as_slice() {
          return self.dispatch_call(callee, only.clone(), receiver, pure, call_args);
        }
        // Classes made by the same `__init__` are made together, as alternatives.
        let members = self.merge_shared_constructors(members);
        // Methods each of a different one of a group of alternatives: on the path where one
        // runs, that one is the object, and the others do not exist.
        let receivers = self.alternative_receivers(&members);
        let before = self.scope.clone();
        let made_from = crate::heap::Mark::now();
        let mut made = Vec::new();
        let mut result: Option<Ty> = None;
        let mut reached_by_each: Vec<Scope> = Vec::new();
        // What each finds, kept once all have been called if every one found it.
        let mut found_by_each: Vec<Findings> = Vec::new();
        for member in members {
          // Calling `None` raises; that path does not go on.
          if matches!(member, Callee::One(Ty::None)) {
            continue;
          }
          // Each possibility is a copy of the whole state to work on and join back, which
          // is work that no statement accounts for.
          match self.fuel.checked_sub(UNION_CALLEE_COST) {
            Some(left) => self.fuel = left,
            None => self.exhausted = true,
          }
          self.scope = before.clone();
          let marks = self.findings_mark();
          let returned = self.as_one_of_several(|this| match member {
            Callee::One(member) => this.dispatch_call(callee, member, receiver, pure, call_args),
            Callee::Together(classes, init) => {
              this.instantiate_together(&classes, &init, call_args)
            }
          });
          found_by_each.push(self.take_findings(&marks));
          made.push(returned.clone());
          result = Some(match result {
            Some(result) => result.join(&returned),
            None => returned,
          });
          reached_by_each.push(std::mem::replace(&mut self.scope, before.clone()));
        }
        // Each alternative is as the path on which it was the object left it.
        if let Some(receivers) = &receivers
          && reached_by_each.len() == receivers.len()
        {
          let states: Vec<Vec<(ObjectRef, Ty)>> = receivers
            .iter()
            .zip(&reached_by_each)
            .map(|(objects, reached)| {
              objects
                .iter()
                .map(|object| (*object, reached.heap.contents(*object)))
                .collect()
            })
            .collect();
          for (at, reached) in reached_by_each.iter_mut().enumerate() {
            for (other, state) in states.iter().enumerate() {
              if other == at {
                continue;
              }
              for (object, contents) in state {
                reached.heap.store(*object, contents.clone());
              }
            }
          }
        }
        let mut after: Option<Scope> = None;
        for reached in reached_by_each {
          after = Some(match after {
            Some(mut after) => {
              after.merge_as(reached, Cause::Ordinary(self.depth()));
              after
            }
            None => reached,
          });
        }
        self.scope = after.unwrap_or(before);
        // An error only some of them would give is not reported; one each gives is.
        self.keep_common_findings(found_by_each);
        self.note_alternatives(&made, made_from);
        result.unwrap_or(Ty::External)
      }
      _ => {
        // Code we cannot see gets the arguments (and the object, for a method) and may do
        // anything to them.
        if self.is_callable(&callee_ty) == Some(false) {
          self.error(
            Rule::NotCallable,
            format!("`{}` is not callable", self.show(&callee_ty)),
            module.span(callee),
          );
          return Ty::Error;
        }
        // A value declared `Callable[[A, B], R]` (PEP 484): a callable that takes those
        // arguments, by position, and gives an `R`. Which one it is is not known, so it is not
        // followed; what is said of the call rests on the annotation.
        // A shape the checker requires of what it does not know (see `argument_shape`) is
        // not one: only what an annotation declares is.
        let declared_return = match &callee_ty {
          Ty::Declared(held) if let Ty::Callable { params, ret, .. } = &**held => {
            self.relied_on_declared.set(true);
            if let Some(params) = params
              && call_args.handed.is_empty()
            {
              let takes = params.len();
              let given = call_args.args.len() + call_args.keywords.len();
              let shown = self.show(&callee_ty);
              let problem = if given != takes {
                Some((Rule::Arity, format!("it takes {takes} argument(s), by position, but is given {given}")))
              } else {
                call_args.keywords.first().map(|(keyword, _)| {
                  (Rule::KeywordArgument, format!("it takes its arguments by position, but is given `{keyword}` by name"))
                })
              };
              if let Some((rule, reason)) = problem {
                self.error(
                  rule,
                  format!("`{shown}` cannot be called this way: {reason}"),
                  module.span(call_args.call),
                );
              }
            }
            Some((**ret).clone())
          }
          _ => None,
        };
        // A builtin raises only what builtins raise, unless it runs a method of what it is
        // given, which may raise anything; anything else may raise anything.
        if !pure
          || call_args
            .arg_tys
            .iter()
            .chain(&call_args.keyword_tys)
            .any(|ty| !matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::None))
        {
          self.may_raise_anything();
        }
        if pure
          && matches!(&module.exprs[callee], Expr::Name(name) if matches!(name.as_str(), "sum" | "any" | "all"))
          && let (Some(expr), Some(ty)) = (call_args.args.first(), call_args.arg_tys.first())
          && self.cannot_go_through(*expr, ty)
        {
          return Ty::Never;
        }
        if pure {
          // Even these call methods of what they are given: `len` calls `__len__`.
          if let Expr::Name(builtin) = &module.exprs[callee] {
            for ty in call_args.arg_tys.clone() {
              if ty.instance_class().is_some() && matches!(builtin.as_str(), "sum" | "round") {
                // Added to, or asked for a number, by whichever of its methods that takes.
                self.used_unseen(&ty);
              } else if ty.instance_class().is_some() {
                self.touch_dunders(builtin, &ty);
              } else if builtin == "hash" {
                // A tuple's hash is made from those of its items: their `__hash__`.
                self.hashed_through(&ty, &["__hash__"]);
              } else if super::library::builtins::CONTENT_USING_BUILTINS.contains(&builtin.as_str())
              {
                // What a container holds is formatted, added up or tested in turn.
                self.contents_used_through(&ty, super::SHOWING);
              }
            }
          }
          // An object given by keyword is used as the builtin sees fit: `print(file=out)`
          // calls `out.write`.
          for ty in call_args.keyword_tys.clone() {
            self.used_unseen(&ty);
          }
        } else {
          let said = crate::heap::explaining().then(|| {
            let called = self.show(&callee_ty).to_string();
            match receiver {
              Some((_, object)) => format!(
                "handed to what is called here, `{called}`, read from `{}`, which is not followed",
                self.show(object)
              ),
              None => format!("handed to what is called here, `{called}`, which is not followed"),
            }
          });
          let _reason = crate::heap::GivingUp::new(said);
          self.escape_args(call_args);
          // A value set on the object itself is not handed the object when called, as a
          // method of its class is. Nor can it hold the object already: code not followed
          // that had it would have made the object unknown.
          let own_value = self.calls_own_value(callee, receiver.as_ref());
          if let Some((receiver, receiver_ty)) = receiver
            && !own_value
          {
            self.escape_expr(*receiver, receiver_ty);
          }
        }
        match declared_return {
          Some(ret) => self.declared_value(&ret),
          None => Ty::External,
        }
      }
    }
  }

  /// Whether what `callee` names was set on the object it is read from itself: it is not handed
  /// that object when it is called, as a method of the object's class is.
  fn calls_own_value(&self, callee: ExprId, receiver: Option<&(ExprId, Ty)>) -> bool {
    match (&self.module.exprs[callee], receiver) {
      (Expr::Attribute { attr, .. }, Some((_, receiver_ty))) => matches!(
        self.load(receiver_ty),
        Ty::Instance { attrs, .. } if attrs.contains_key(attr)
      ),
      _ => false,
    }
  }

  /// Whether `callee` is a method bound to the object it is read from, or to one of those that
  /// may be.
  fn method_of_receiver(&self, callee: &Ty, receiver: Option<&(ExprId, Ty)>) -> bool {
    let (Ty::BoundMethod { receiver: bound, .. }, Some((_, object))) = (callee, receiver) else {
      return false;
    };
    let may_be = |one: &Ty| match object {
      Ty::Union(members) => members.contains(one),
      object => object == one,
    };
    match &**bound {
      Ty::Union(members) => members.iter().all(may_be),
      one => may_be(one),
    }
  }

  /// For `super(class, receiver)` with a class as `receiver`: the classes of the project
  /// after `class` in the receiver's own order, which is what `super` searches (Library
  /// Reference, `super`), where that order is known: the receiver is a class of the project
  /// that has `class` among its own, and its metaclass leaves `mro` to `type`.
  pub(super) fn super_class_order(&self, class: ClassId, receiver: &Ty) -> Option<Vec<usize>> {
    let Ty::Class { id, .. } = receiver.undeclared().0 else {
      return None;
    };
    let info = &self.classes[*id];
    if info.replaced || info.handed_on {
      return None;
    }
    if let Some(Ty::Class { id: meta, .. }) = &info.made_by
      && self.classes[*meta]
        .mro
        .iter()
        .any(|member| self.own_class_attribute(*member, "mro").is_some())
    {
      return None;
    }
    let at = info.mro.iter().position(|member| *member == class)?;
    Some(info.mro[at + 1..].to_vec())
  }

  /// `super(class, receiver)`: of an object that may be any of several, one for each of
  /// them. Of one whose class is not known, nothing known, and the object is handed to
  /// whatever runs.
  pub(super) fn super_of(&mut self, class: ClassId, receiver: Ty) -> Ty {
    let members = match &receiver {
      Ty::Union(members) => members.to_vec(),
      receiver => vec![receiver.clone()],
    };
    // A class of the project, `cls` in a classmethod or a metaclass's `__new__`, whose order
    // `super(C, cls)` looks past `C` in (see `lookup_attribute`).
    let known = |this: &Self, member: &Ty| {
      this.class_of(member).is_some() || this.super_class_order(class, member).is_some()
    };
    if members.iter().all(|member| known(self, member)) {
      // Each a member of its own: two objects' `super` are two.
      let mut supers: Vec<Ty> = members
        .into_iter()
        .map(|member| Ty::Super {
          class,
          receiver: Box::new(member),
        })
        .collect();
      return match supers.len() {
        1 => supers.pop().unwrap(),
        _ => Ty::Union(supers.into()),
      };
    }
    self.escape(&receiver);
    Ty::External
  }

  /// Of what a call may be calling, the methods that objects which are alternatives to each
  /// other (see [`crate::heap::Heap::make_alternatives`]) each have from the same definition, as one
  /// method of whichever of them it is: it runs once, and what it does to the object is done
  /// to whichever that is.
  fn merge_shared_methods(&self, members: Vec<Ty>) -> Vec<Ty> {
    let mut merged: Vec<Ty> = Vec::new();
    // For each method made of several: where it is, and its objects.
    let mut groups: Vec<(usize, FuncId, crate::ty::ObjId, Vec<Ty>)> = Vec::new();
    for member in members {
      if let Ty::BoundMethod { receiver, function } = &member
        && let (Ty::Ref(object), Ty::Function { id, .. }) = (&**receiver, &**function)
        && let Some(group) = self.scope.heap.group_of(*object)
      {
        if let Some((at, ..)) = groups
          .iter()
          .find(|(_, function, of, _)| function == id && *of == group)
        {
          let at = *at;
          if let Ty::BoundMethod { receiver, .. } = &mut merged[at] {
            let objects = std::mem::replace(&mut **receiver, Ty::External);
            **receiver = Ty::union([objects, Ty::Ref(*object)]);
          }
          continue;
        }
        groups.push((merged.len(), *id, group, Vec::new()));
      }
      merged.push(member);
    }
    // Only objects that are each a different one of the group: otherwise, each on its own.
    let mut out = Vec::new();
    for member in merged {
      match &member {
        Ty::BoundMethod { receiver, function } if matches!(&**receiver, Ty::Union(_)) => {
          let Ty::Union(objects) = &**receiver else {
            unreachable!()
          };
          if self.scope.heap.alternatives_of(objects).is_some() {
            out.push(member.clone());
          } else {
            for object in objects {
              out.push(Ty::BoundMethod {
                receiver: Box::new(object.clone()),
                function: function.clone(),
              });
            }
          }
        }
        _ => out.push(member),
      }
    }
    out
  }

  /// Of what a call may be calling, the classes whose objects the same `__init__` makes,
  /// with nothing else of theirs running first, gathered to be made together.
  fn merge_shared_constructors(&self, members: Vec<Ty>) -> Vec<Callee> {
    let mut out: Vec<Callee> = Vec::new();
    for member in members {
      let shared = match &member {
        Ty::Class { id, .. } if !self.classes[*id].construction_unknown => {
          match self.class_attribute(*id, "__init__") {
            Some(init @ Ty::Function { .. }) => Some(init.clone()),
            _ => None,
          }
        }
        _ => None,
      };
      let (Some(init), Ty::Class { id, name }) = (shared, &member) else {
        out.push(Callee::One(member));
        continue;
      };
      let together = out.iter_mut().find_map(|callee| match callee {
        Callee::Together(classes, same) if *same == init => Some(classes),
        _ => None,
      });
      match together {
        Some(classes) => classes.push((*id, name.to_string())),
        None => out.push(Callee::Together(vec![(*id, name.to_string())], init)),
      }
    }
    // One alone is made as any class is.
    out
      .into_iter()
      .map(|callee| match callee {
        Callee::Together(mut classes, _) if classes.len() == 1 => {
          let (id, name) = classes.pop().unwrap();
          Callee::One(Ty::Class {
            id,
            name: name.into(),
          })
        }
        callee => callee,
      })
      .collect()
  }

  /// Objects of each of `classes`, which `init` makes, as alternatives: `init` runs once, for
  /// whichever of them is made.
  fn instantiate_together(
    &mut self,
    classes: &[(ClassId, String)],
    init: &Ty,
    call: &CallArgs<'_>,
  ) -> Ty {
    let Ty::Function { id, params, .. } = init else {
      return Ty::External;
    };
    let id = *id;
    let instances: Vec<Ty> = classes
      .iter()
      .map(|(class, name)| {
        self.alloc(Ty::Instance {
          class: *class,
          name: name.clone().into(),
          attrs: IndexMap::default().into(),
          partial: false,
        })
      })
      .collect();
    let group = instances
      .iter()
      .filter_map(Ty::object_ref)
      .map(|object| object.id)
      .collect::<Vec<_>>();
    self.scope.heap.make_alternatives(&group);
    let made = Ty::union(instances);
    let name = classes
      .iter()
      .map(|(_, name)| name.as_str())
      .collect::<Vec<_>>()
      .join(" | ");
    let self_param = self.def(id).params.first().map(|p| p.name.clone());
    match (
      self.call_function(&name, id, params, Some(made.clone()), call),
      self_param,
    ) {
      (Ok((_, mut frame)), Some(self_param)) => match frame.vars.swap_remove(self_param.as_str()) {
        Some(after) if after == made => after,
        _ => Ty::External,
      },
      (Err(skipped), _) => {
        if skipped.unfollowed() {
          self.unevaluated(id, skipped);
          self.escape_args(call);
        }
        // What it returns is the object made, which is not known.
        self.summarized = None;
        Ty::External
      }
      (Ok(_), None) => Ty::External,
    }
  }

  /// For a call of several methods each of different objects of one group of alternatives,
  /// the objects each is a method of, in order; `None` for any other call.
  fn alternative_receivers(&self, members: &[Callee]) -> Option<Vec<Vec<ObjectRef>>> {
    let mut receivers = Vec::new();
    let mut all = Vec::new();
    for member in members {
      let Callee::One(Ty::BoundMethod { receiver, .. }) = member else {
        return None;
      };
      let objects: Vec<Ty> = match &**receiver {
        Ty::Union(objects) => objects.to_vec(),
        object => vec![object.clone()],
      };
      let mut refs = Vec::new();
      for object in &objects {
        let Ty::Ref(object) = object else {
          return None;
        };
        refs.push(*object);
      }
      all.extend(objects);
      receivers.push(refs);
    }
    self.scope.heap.alternatives_of(&all)?;
    Some(receivers)
  }

  /// Records the objects calls of several classes each made, if each made a new one: they
  /// are alternatives, only one of which is made on any path.
  fn note_alternatives(&mut self, made: &[Ty], since: crate::heap::Mark) {
    let mut objects = Vec::new();
    let made: Vec<&Ty> = made
      .iter()
      .flat_map(|value| match value {
        Ty::Union(members) => members.iter().collect::<Vec<_>>(),
        value => vec![value],
      })
      .collect();
    for value in made {
      match value {
        Ty::Ref(object)
          if matches!(object.kind, ObjectKind::Instance(_))
            && since.made_since(object.id)
            && !objects.contains(&object.id) =>
        {
          objects.push(object.id);
        }
        // Something else: what it is, is not one of a group.
        _ => return,
      }
    }
    if objects.len() < 2 {
      return;
    }
    self.scope.heap.make_alternatives(&objects);
  }

  /// What a call of function `id` gives when its body was not followed: what it is declared
  /// to return, taken on trust, or else what its definition was inferred to (`inferred`).
  fn unfollowed_result(&mut self, id: FuncId, inferred: &Ty) -> Ty {
    // Applied from its summary: it may also give back objects it was handed or reaches.
    let summarized = self.summarized.take();
    let result = self.unfollowed_value(id, inferred);
    match summarized {
      Some(objects) if objects != Ty::Never => Ty::union([result, objects]),
      _ => result,
    }
  }

  fn unfollowed_value(&mut self, id: FuncId, inferred: &Ty) -> Ty {
    let def = self.def(id);
    if def.is_generator {
      // What it was worked out to give for these arguments, or else for any. The generator
      // holds the objects it gives, and may give one again after changing it.
      let generated = self
        .generated
        .take()
        .map(|elements| Ty::Iterator(Box::new(elements)));
      let known =
        generated.or_else(|| matches!(inferred, Ty::Iterable(_) | Ty::Iterator(_)).then(|| inferred.clone()));
      if let Some(known) = known {
        let attached = self.scope.heap.attach(&known);
        for object in self.scope.heap.reachable(&attached) {
          self.scope.heap.lose(object);
        }
        return attached;
      }
    }
    if let Some(annotation) = &def.returns {
      let declared = self.resolve(self.functions[id].module, annotation);
      // A generator or coroutine function is declared by what it yields or returns in the
      // end, not by what calling it gives.
      let applies = !def.is_deferred
        || (def.is_coroutine && self.awaited_followed)
        || matches!(declared, Ty::Iterable(_) | Ty::Iterator(_));
      // Of one with overloads, which of several things it gives is for them to say (PEP 484).
      let for_overloads = def.is_overloaded && matches!(declared, Ty::Union(_));
      if applies && !for_overloads && declared != Ty::External {
        return self.declared_value(&declared);
      }
      // Only declared, and to return something that is not understood.
      if def.is_declaration {
        return Ty::External;
      }
    }
    self.scope.heap.attach(inferred)
  }

  /// Function `id` was called but its body was not followed.
  fn unevaluated(&mut self, id: FuncId, skipped: Skipped) {
    // Its body ran, or runs, without being followed: it may have raised anything.
    if !matches!(skipped, Skipped::Rejected | Skipped::Deferred) {
      self.may_raise_anything();
    }
    self.handing_to_project = matches!(skipped, Skipped::NotRun);
    match skipped {
      Skipped::Rejected => {}
      // It has run, or is running: whatever it can reach may have changed.
      Skipped::NotRun => {
        let because = self.skipped_because;
        // Named only where the run explains what it gives up on.
        let name = if crate::heap::explaining() {
          self.def(id).name.clone()
        } else {
          String::new()
        };
        crate::heap::giving_up_because(
          || format!("the call of `{name}` was not followed ({because})"),
          || self.run_unseen(id),
        );
      }
      // It may run at any time from now on.
      Skipped::Deferred => self.release_function(id),
      // What it does is not in the project to be followed; the caller forgets what it was
      // given.
      Skipped::Declared => {}
      // Done from its summary, or to be done for the call it is part of.
      Skipped::Summarized | Skipped::Unwinding => {}
    }
  }

  /// The call was not evaluated, so what it does to its arguments is not known.
  fn escape_args(&mut self, call: &CallArgs<'_>) {
    let to_project = std::mem::take(&mut self.handing_to_project);
    let positional = call.positional();
    let keywords = call.keyword_args().map(|(_, arg, ty)| (arg, ty));
    let maybe = call
      .handed
      .maybe_keywords
      .iter()
      .map(|(_, ty)| (call.call, ty));
    let rest = call.handed.rest.iter().map(|ty| (call.call, ty));
    let all: Vec<(ExprId, Ty)> = positional
      .chain(rest)
      .chain(keywords)
      .chain(maybe)
      .map(|(arg, ty)| (arg, ty.clone()))
      .collect();
    let handed: Vec<Ty> = all.iter().map(|(_, ty)| ty.clone()).collect();
    self.note_handed_with_filler(&handed);
    for (arg, ty) in all {
      if to_project {
        self.note_given_unseen_names(&ty);
      }
      self.escape_expr(arg, &ty);
    }
  }

  /// Whether a call of `callee` that hands on arguments is followed: it is the project's own
  /// function or method, a class of the project's whose `__init__` is, and which nothing
  /// else makes (no `__new__`, no metaclass), or an object whose class's `__call__` is.
  fn follows_handed(&self, callee: &Ty) -> bool {
    match callee {
      Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) => matches!(
        self.class_attribute(*class, CALL),
        Some(Ty::Function { .. })
      ),
      Ty::Function { .. } => true,
      Ty::BoundMethod { function, .. } => matches!(**function, Ty::Function { .. }),
      // What `functools.partial` made calls what it holds.
      Ty::Made(stub, made_with) if &*stub.name == "functools.partial" => {
        let (function, ..) = partial_parts((**made_with).clone());
        self.follows_handed(&function)
      }
      Ty::Class { id, .. } => {
        !self.classes[*id].construction_unknown
          && matches!(
            self.class_attribute(*id, "__init__"),
            Some(Ty::Function { .. })
          )
      }
      // One of a few, each followed (a class picked by name from a table of them).
      Ty::Union(members) => {
        members.len() <= MAX_UNION_CALLEES
          && members.iter().all(|member| self.follows_handed(member))
      }
      _ => false,
    }
  }

  /// Calls `key` with each of `elements`, as `sorted(..., key=key)` does: not at all when there
  /// are none, which is not known unless the collection is known to be empty.
  pub(super) fn call_key(&mut self, key: &Ty, elements: Ty) {
    if elements == Ty::Never {
      return;
    }
    self.conditional += 1;
    self.call_with(key, vec![elements]);
    self.conditional -= 1;
  }

  /// What calling `callee` with arguments of these types gives, for a call a builtin makes
  /// rather than one written in the source. A function of the project is evaluated; `None`
  /// (as in `key=None`) is no call; anything else may do anything with the arguments.
  pub(super) fn call_with(&mut self, callee: &Ty, args: Vec<Ty>) -> Ty {
    match callee {
      Ty::None => Ty::External,
      Ty::Function { id, .. } => match self.call_value(*id, args.clone()) {
        Some(produced) => produced,
        None => {
          self.run_unseen(*id);
          for arg in &args {
            self.escape(arg);
          }
          Ty::External
        }
      },
      // A method of an object (`key=ctx.sort_key`) is handed the object first. One of a
      // declared object may be a subclass's, so it is not followed.
      Ty::BoundMethod { receiver, function }
        if !self.scope.heap.is_declared(receiver)
          && let Ty::Function { id, .. } = **function =>
      {
        let mut all = vec![(**receiver).clone()];
        all.extend(args);
        self.call_value(id, all.clone()).unwrap_or_else(|| {
          self.run_unseen(id);
          for arg in &all {
            self.escape(arg);
          }
          Ty::External
        })
      }
      // What `functools.partial` made calls what it holds, with what it holds first.
      Ty::Made(stub, made_with) if &*stub.name == "functools.partial" => {
        let (function, mut all, keywords) = partial_parts((**made_with).clone());
        all.extend(args);
        if keywords.is_empty() {
          return self.call_with(&function, all);
        }
        all.push(function);
        all.extend(keywords.into_iter().map(|(_, value)| value));
        self.escape_all(&all);
        Ty::External
      }
      _ => {
        let handed: Vec<Ty> = std::iter::once(callee.clone()).chain(args).collect();
        self.escape_all(&handed);
        Ty::External
      }
    }
  }

  /// The type of the elements of the iterable `iterable`, for a builtin that goes through them.
  /// For anything but the collections we model, iterating runs code we do not follow, so the
  /// object is forgotten and its elements are unknown.
  pub(super) fn consume_iterable(&mut self, iterable: ExprId) -> Ty {
    let ty = self.read_only(iterable);
    let held = self.load(&ty);
    self.elements_consumed(iterable, &ty, held)
  }

  /// What [`Self::consume_iterable`] gives, or `None` when the iterable is known to be empty;
  /// with how many items going through it gives, when that is known (see
  /// [`Self::known_len`]): as it was before anything went through it.
  pub(super) fn consume_iterable_counted(
    &mut self,
    iterable: ExprId,
  ) -> (Option<Ty>, Option<usize>) {
    let ty = self.read_only(iterable);
    let held = self.load(&ty);
    if known_empty(&held) {
      return (None, Some(0));
    }
    let count = self.known_len(&ty);
    (Some(self.elements_consumed(iterable, &ty, held)), count)
  }

  /// What an iterator made from the value of `iterable` goes through (see
  /// [`crate::ty::ViewOf::Iterator`]), and whether that is the object itself: a list, set or
  /// dict, whose items may change before the iterator gets to them. Anything else is an
  /// [`Ty::Iterable`] of what it gives, which nothing changes.
  pub(super) fn iterator_source(&mut self, iterable: ExprId) -> (Ty, bool) {
    let ty = self.read_only(iterable);
    let held = self.load(&ty);
    if self.changes_under_iterator(&ty) {
      return (ty, true);
    }
    let elements = self.elements_consumed(iterable, &ty, held);
    (Ty::Iterable(Box::new(elements)), false)
  }

  /// As [`Self::iterator_source`], for a value handed to a function of a library.
  pub(super) fn iterator_source_handed(&mut self, iterable: &Ty) -> (Ty, bool) {
    if self.changes_under_iterator(iterable) {
      return (iterable.clone(), true);
    }
    (Ty::Iterable(Box::new(self.elements_handed(iterable))), false)
  }

  /// Whether `ty` is an object whose items an iterator made from it reads only as it is gone
  /// through, and which may change before then (a list, set or dict), or one of several such.
  fn changes_under_iterator(&self, ty: &Ty) -> bool {
    let changes = |one: &Ty| {
      matches!(one, Ty::Ref(_))
        && matches!(self.load(one), Ty::List(..) | Ty::Set(..) | Ty::Dict { .. })
    };
    match ty {
      Ty::Union(members) => members.iter().all(changes),
      one => changes(one),
    }
  }

  /// Those of `members`, a value that is one of them, that going through gives items of (see
  /// [`crate::ty::holding_something`]).
  pub(super) fn holding_something<'a>(&self, members: &'a [Ty]) -> Vec<&'a Ty> {
    crate::ty::holding_something(members, &|member: &Ty| self.load(member))
  }

  /// What going through `iterable`, a value handed to a function of a library that goes
  /// through it, gives: what a collection modelled holds, what a stub class declares, or what
  /// an object of the project's own methods give. Anything else is handed on, its items not
  /// known. Whether it can be gone through at all is the stub's to say, where it is checked.
  pub(super) fn elements_handed(&mut self, iterable: &Ty) -> Ty {
    if let Ty::Union(members) = iterable {
      let members: Vec<Ty> = self.holding_something(members).into_iter().cloned().collect();
      return Ty::union(members.iter().map(|member| self.elements_handed(member)));
    }
    match self.load(iterable) {
      held @ (Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Range(_)
      | Ty::Iterable(_)
      | Ty::Iterator(_)) => held.iter_element(),
      Ty::StubInstance(stub, arguments) => self.stub_elements(&stub, &arguments, 0).declared_deep(),
      _ => self.elements_through_methods(iterable).unwrap_or_else(|| {
        self.escape(iterable);
        Ty::External
      }),
    }
  }

  pub(super) fn elements_consumed(&mut self, iterable: ExprId, ty: &Ty, held: Ty) -> Ty {
    match held {
      Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Range(_)
      | Ty::Iterable(_)
      | Ty::Iterator(_) => held.iter_element(),
      // What the stub of its class says iterating over it gives.
      Ty::StubInstance(stub, arguments) => self.stub_elements(&stub, &arguments, 0).declared_deep(),
      _ if self.is_iterable(ty) == Some(false) => {
        let message = format!("`{}` is not iterable", self.show(ty));
        self.error(Rule::NotIterable, message, self.module.span(iterable));
        self.consumed_not_iterable = true;
        Ty::Never
      }
      // One of several, none of which runs code of the project's when gone through.
      Ty::Union(members) if members.iter().all(|member| member.instance_class().is_none()) => {
        self.elements_handed(ty)
      }
      // An object of the project's is gone through with its own methods, as a loop does.
      _ => self.elements_through_methods(ty).unwrap_or_else(|| {
        self.escape_expr(iterable, ty);
        Ty::External
      }),
    }
  }

  /// Why `actual` cannot be passed where `required` is expected, or `None` if it can.
  fn constraint_violation(&self, actual: &Ty, required: &Ty) -> Option<String> {
    // A lost value may be anything: nothing is said of it.
    if actual.is_lost() {
      return None;
    }
    // A value that may be several things must be acceptable as each of them.
    if let Ty::Union(members) = actual {
      // Of the stub classes a stub says it may be of, code tells which it has in ways not
      // followed (`node.nodeType`): one lacking what is needed says something only when
      // each of them does.
      let of_stub_class =
        |member: &Ty| matches!(self.scope.heap.load(member), Ty::StubInstance(..));
      // What a stub's list says is relied on only for what is reported.
      let relied = self.relied_on_stub.get();
      let each_fails = members
        .iter()
        .filter(|member| of_stub_class(member))
        .all(|member| self.constraint_violation(member, required).is_some());
      self.relied_on_stub.set(relied);

      return members
        .iter()
        .filter(|member| each_fails || !of_stub_class(member))
        .find_map(|member| {
          let reason = self.constraint_violation(member, required)?;
          Some(format!("{reason} when it is `{}`", self.show(member)))
        });
    }
    match required {
      Ty::Union(alternatives) => {
        let mut reason = None;
        for alternative in alternatives {
          let violation = self.constraint_violation(actual, alternative)?;
          // Explain the structural alternative rather than "expected `None`".
          if reason.is_none() || *alternative != Ty::None {
            reason = Some(violation);
          }
        }
        reason
      }
      Ty::None => match actual.is_none() {
        Some(false) => Some("expected `None`".to_string()),
        _ => None,
      },
      Ty::Callable {
        params, keywords, ..
      } => self.call_problem(actual, params.as_ref().map(Vec::len), keywords),
      Ty::Iterable(required) => {
        if self.is_iterable(actual) == Some(false) {
          return Some("it is not iterable".to_string());
        }
        // What iterating over it gives is only known for the builtin collections.
        let held = self.load(actual);
        let element = match &held {
          Ty::List(..) | Ty::Set(..) | Ty::Dict { .. } | Ty::Tuple(_) | Ty::Str(_) | Ty::StrAround(_) => {
            held.iter_element()
          }
          _ => return None,
        };
        let reason = self.constraint_violation(&element, required)?;
        // A tuple holds the items it is known to; a string written out, its characters.
        let known = match &held {
          Ty::Tuple(_) => true,
          Ty::Str(Some(text)) => !text.is_empty(),
          _ => false,
        };
        if !known {
          self.relied_on_element.set(true);
        }
        Some(format!("its elements: {reason}"))
      }
      Ty::Duck(attrs) => {
        for (name, attr) in attrs.iter().filter(|(_, attr)| attr.required) {
          // Being called, or iterated over, is not something to look up on the argument.
          if name == CALL || name == ITER {
            match self.constraint_violation(actual, &attr.ty) {
              Some(reason) => return Some(reason),
              None => continue,
            }
          }
          // Being looked through by `in`: `__contains__`, or being iterable.
          if name == CONTAINS {
            match self.supports_membership(actual) {
              Some(false) => return Some("`in` cannot look through it".to_string()),
              _ => continue,
            }
          }
          // An operator is answered by a method of the class, which is not found the way
          // an attribute is.
          if OPERATOR_METHODS.contains(&name.as_str()) {
            match self.defines_operator(actual, name) {
              Some(false) => return Some(format!("it does not define `{name}`")),
              _ => continue,
            }
          }
          let has = match actual {
            Ty::None if !super::is_dunder(name) => Some(false),
            Ty::None => None,
            // An object of a class of the standard library, or a builtin value, its stub
            // says lacks it: what is said of it rests on the stub, as on an annotation.
            _ if !super::is_dunder(name)
              && !self.probed.contains(name.as_str())
              && !self.assigned_not_on_self.contains(name.as_str())
              && self.stub_lacks(actual, name).is_some() =>
            {
              match self.never_has(actual, name) {
                true => self.found_never_has.set(true),
                false => self.relied_on_stub.set(true),
              }
              Some(false)
            }
            _ => self.has_attribute(actual, name),
          };
          match has {
            Some(false) => return Some(format!("missing attribute `{name}`")),
            Some(true) => {
              let actual_attr = self.lookup_attribute(actual, name).unwrap_or(Ty::External);
              if let Some(reason) = self.constraint_violation(&actual_attr, &attr.ty) {
                return Some(format!("attribute `{name}`: {reason}"));
              }
            }
            None => {}
          }
        }
        None
      }
      _ => None,
    }
  }

  /// Whether a handler around this point catches something a `raise` written in the body of
  /// `func` raises (8.4). What the function does with an argument it requires something of may
  /// be one of those, rather than the failure the requirement names.
  fn raises_own_into_handler(&self, func: FuncId) -> bool {
    if self.catching.is_empty() {
      return false;
    }
    let mut raised = Vec::new();
    self.written_raises(&self.def(func).body, func, &mut raised);
    raised.iter().any(|class| {
      self.catching.iter().any(|frame| match (&frame.classes, class) {
        (None, _) | (_, None) => true,
        (Some(caught), Some(class)) => caught.iter().any(|caught| self.stdlib.inherits(*class, *caught)),
      })
    })
  }

  /// The builtin exception classes the `raise` statements in `body` of `func` raise, by their
  /// stubs' ids, into `raised`: `None` for one that may be anything (a class of the project, a
  /// value, a bare `raise`). Not those of functions and classes defined in it.
  fn written_raises(&self, body: &[hir::Stmt], func: FuncId, raised: &mut Vec<Option<u32>>) {
    let module = &self.modules[self.functions[func].module];
    for stmt in body {
      match stmt {
        hir::Stmt::Raise { value } => {
          let named = value.and_then(|value| match &module.exprs[value] {
            Expr::Name(name) => Some(name),
            Expr::Call { callee, .. } => match &module.exprs[*callee] {
              Expr::Name(name) => Some(name),
              _ => None,
            },
            _ => None,
          });
          let class = named
            .filter(|name| !module.bound_names.contains(*name))
            .and_then(|name| self.builtin_exception(name));
          raised.push(class);
        }
        hir::Stmt::If { body, orelse, .. }
        | hir::Stmt::While { body, orelse, .. }
        | hir::Stmt::For { body, orelse, .. } => {
          self.written_raises(body, func, raised);
          self.written_raises(orelse, func, raised);
        }
        hir::Stmt::Try {
          body,
          handlers,
          orelse,
          finalbody,
          ..
        } => {
          self.written_raises(body, func, raised);
          for handler in handlers {
            self.written_raises(&handler.body, func, raised);
          }
          self.written_raises(orelse, func, raised);
          self.written_raises(finalbody, func, raised);
        }
        hir::Stmt::With { body, .. } => self.written_raises(body, func, raised),
        // What is not gone through may raise anything.
        hir::Stmt::Unsupported { .. } => raised.push(None),
        _ => {}
      }
    }
  }

  /// Whether a value of type `ty` can be called at all, when that is certain either way.
  pub(super) fn is_callable(&self, ty: &Ty) -> Option<bool> {
    let held = self.load(ty);
    // Given up on, an instance is still of its class, where calling it is looked up (data model
    // 3.3.10: a special method is found on the type, not the object).
    if held == Ty::External
      && let Some(class) = self.given_up_instance_class(ty)
      && self.class_attribute(class, CALL).is_some()
    {
      return Some(true);
    }
    match &held {
      Ty::Function { .. } | Ty::Class { .. } | Ty::BoundMethod { .. } | Ty::Stub(_) | Ty::Callable { .. } => Some(true),
      Ty::Made(stub, _) if &*stub.name == "functools.partial" => Some(true),
      held if held.is_coroutine() => Some(false),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::List(..)
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Set(..)
      | Ty::Dict { .. } => Some(false),
      Ty::Instance { class, .. } => {
        if self.class_attribute(*class, CALL).is_some() {
          Some(true)
        } else if self.is_opaque(*class) {
          None
        } else {
          Some(false)
        }
      }
      // An object of `object` itself (`object()`), which has no `__call__`.
      Ty::StubInstance(stub, _)
        if &*stub.name == "builtins.object" && !self.scope.heap.is_declared(ty) =>
      {
        Some(false)
      }
      _ => None,
    }
  }

  /// Whether a value of type `ty` is a class, when that is certain either way: an object of a
  /// class built only from the project's is not, unless that class is a metaclass.
  pub(super) fn is_class(&self, ty: &Ty) -> Option<bool> {
    // What a declared object is is taken on trust, not known.
    if self.scope.heap.is_declared(ty) {
      return None;
    }
    match &self.load(ty) {
      Ty::Class { .. } => Some(true),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::None
      | Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Function { .. }
      | Ty::BoundMethod { .. }
      | Ty::Module(_) => Some(false),
      Ty::Instance { class, .. } => {
        let only_the_projects = !self.is_opaque(*class)
          && !self.classes[*class]
            .mro
            .iter()
            .any(|base| self.classes[*base].outside);
        only_the_projects.then_some(false)
      }
      Ty::Union(members) => same_for_each(members.iter().map(|member| self.is_class(member))),
      _ => None,
    }
  }

  /// Whether a value of type `ty` can be iterated over, when that is certain either way.
  /// Whether `in` can look through a value of type `ty`, when that is certain either way: it
  /// asks the class's `__contains__`, or goes through it as a loop does.
  pub(super) fn supports_membership(&self, ty: &Ty) -> Option<bool> {
    match &self.load(ty) {
      Ty::Instance { class, .. } if self.class_attribute(*class, CONTAINS).is_some() => Some(true),
      held => self.is_iterable(held),
    }
  }

  /// What `expr` gives is gone through to the end where it is written (see
  /// [`TyCheck::run_through`]).
  pub(super) fn runs_through(&mut self, expr: ExprId) {
    if matches!(
      self.module.exprs[expr],
      Expr::Call { .. } | Expr::ForwardingCall { .. } | Expr::UnpackingCall { .. }
    ) {
      self.run_through.insert((self.current, expr));
    }
  }

  /// The arguments of a call of `function` that may not be `None`, if any may not: `TypeError` is raised
  /// whatever the others are.
  fn refusing_none(
    &self,
    function: &str,
    call: ExprId,
    args: &[ExprId],
    keywords: &[(String, ExprId)],
  ) -> Option<super::RefusingNone> {
    let places = super::library::refuses_none::refused_by(function);
    if places.is_empty() {
      return None;
    }
    let span = self.module.span(call);
    if self.on_python2() || self.module.names.py2_only.iter().any(|range| range.contains_range(span)) {
      return None;
    }
    let given = places.iter().filter_map(|place| match place {
      Place::At(at) => args.get(*at).copied(),
      Place::Named(named) => keywords.iter().find(|(keyword, _)| keyword == named).map(|(_, value)| *value),
    });
    let arguments: Vec<ExprId> = given.collect();
    let function = function.strip_prefix("builtins.").unwrap_or(function).to_string();
    (!arguments.is_empty()).then_some(super::RefusingNone { function, arguments, refused: false })
  }

  /// Reports `None` given to `function` where it refuses that, the arguments being evaluated.
  fn none_refused(&mut self, function: &str, call: &CallArgs<'_>) -> bool {
    let Some(refusing) = self.refusing_none(function, call.call, call.args, call.keywords) else {
      return false;
    };
    let named = call.keywords.iter().map(|(_, value)| value).zip(&call.keyword_tys);
    let mut given = call.args.iter().zip(&call.arg_tys).chain(named);
    let Some((argument, _)) = given.find(|(arg, ty)| **ty == Ty::None && refusing.arguments.contains(arg)) else {
      return false;
    };
    let outer = self.refusing_none.replace(refusing);
    self.note_refused_none(*argument);
    std::mem::replace(&mut self.refusing_none, outer).is_some_and(|refusing| refusing.refused)
  }

  /// `argument` was found to be `None`: reported, if the function being called refuses that.
  pub(super) fn note_refused_none(&mut self, argument: ExprId) {
    if let Some(refusing) = &self.refusing_none
      && !refusing.refused
      && refusing.arguments.contains(&argument)
      && !self.library_name_replaced(hir::last(&refusing.function))
      && let Some(refusing) = &mut self.refusing_none
    {
      // Where what is called is only taken to be the library's (`re.compile("a").match`, by a stub), it
      // is not certain to raise, and what comes after may run.
      refusing.refused =
        !self.relied_on_declared.get() && self.relied_on_unseen.get().is_none() && self.rests_on.is_none();
      let message = format!("`None` cannot be passed to `{}`: it raises `TypeError`", refusing.function);
      let finding = Diagnostic::new(Rule::DuckConstraint, message, self.module.span(argument));
      // `TypeError` alone, which a handler for `AttributeError` lets through.
      self.report_raising(finding, Rule::UnsupportedOperand);
    }
  }

  /// Whether the project puts something else under `name` anywhere, on a module or on anything not
  /// `self`: `time.sleep = f`, `patch("time.sleep")`, `patch.object(time, "sleep")`,
  /// `monkeypatch.setattr(time, "sleep", f)`. What runs under it is then not known to be the library's.
  /// Asked only where `None` was found to be refused, which is seldom.
  fn library_name_replaced(&self, name: &str) -> bool {
    self.assigned_not_on_self.contains(name)
      || self.modules.iter().any(|module| {
        module.exprs.iter().any(|(_, expr)| {
          let Expr::Call { callee, args, .. } = expr else {
            return false;
          };
          let puts = match &module.exprs[*callee] {
            Expr::Name(callee) => matches!(callee.as_str(), "patch" | "setattr"),
            Expr::Attribute { attr, .. } => matches!(attr.as_str(), "patch" | "object" | "setattr"),
            _ => false,
          };
          puts && args.iter().any(|arg| matches!(&module.exprs[*arg], Expr::Str(text) if hir::last(text) == name))
        })
      })
  }

  /// Reports that `ty`, what `expr` gives, cannot be gone through where Python goes through it
  /// there and then, if it certainly has no iterator to give (3.3.7): `TypeError` is raised.
  pub(super) fn cannot_go_through(&mut self, expr: ExprId, ty: &Ty) -> bool {
    let never = self.has_no_iterator(ty);
    if never {
      let message = format!("`{}` is not iterable", self.show(ty));
      self.error(Rule::NotIterable, message, self.module.span(expr));
    }
    never
  }

  /// Whether `ty` certainly has no iterator to give, not only by what a stub lists.
  fn has_no_iterator(&self, ty: &Ty) -> bool {
    let outer = self.relied_on_stub.replace(false);
    let never = self.is_iterable(ty) == Some(false);
    let on_stub = self.relied_on_stub.replace(outer);
    never && !on_stub
  }

  pub(super) fn is_iterable(&self, ty: &Ty) -> Option<bool> {
    let held = self.load(ty);
    match &held {
      Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Range(_)
      | Ty::Iterable(_)
      | Ty::Iterator(_) => Some(true),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::Function { .. }
      | Ty::BoundMethod { .. } => Some(false),
      held if held.is_coroutine() => Some(false),
      Ty::Instance { class, .. } => {
        let opaque = self.is_opaque(*class);
        match self.class_attribute(*class, ITER) {
          // `__iter__ = None` says it is not, whatever else it has (peewee's columns).
          Some(Ty::None) if !opaque => Some(false),
          Some(Ty::None) => None,
          Some(_) => Some(true),
          // `__getitem__` alone also makes an object iterable.
          None if self.class_attribute(*class, "__getitem__").is_some() => Some(true),
          None if opaque => None,
          None => Some(false),
        }
      }
      _ => None,
    }
  }

  /// Whether a value of `ty`'s type has the method `dunder` (`__len__` or `__getitem__`), which
  /// Python looks up on the type (3.3.12): `Some(false)` where it certainly has not, and `len()`
  /// or a subscript raises `TypeError`. A class is subscripted through `__class_getitem__`,
  /// and is not asked here.
  pub(super) fn has_item_method(&self, ty: &Ty, dunder: &str) -> Option<bool> {
    // Only a refusal rests on what is taken on trust: asking otherwise leaves that as it was.
    let relied = self.relied_on_declared.get();
    let has = self.item_method_of(ty, dunder);
    if has != Some(false) {
      self.relied_on_declared.set(relied);
    }
    has
  }

  /// [`TyCheck::has_item_method`], whatever it rests on.
  fn item_method_of(&self, ty: &Ty, dunder: &str) -> Option<bool> {
    let held = self.load(ty);
    let getitem = dunder == "__getitem__";
    match &held {
      Ty::Set(_) => Some(!getitem),
      Ty::List(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Str(_)
      | Ty::StrAround(_)
      | Ty::Range(_) => Some(true),
      // A generator, or what `map`, `filter`, `zip` and the like give: an iterator has neither.
      Ty::Iterator(_)
      | Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::Function { .. }
      | Ty::BoundMethod { .. } => Some(false),
      held if held.is_coroutine() => Some(false),
      Ty::Instance { class, .. } => {
        let opaque = self.is_opaque(*class);
        match self.class_attribute(*class, dunder) {
          Some(Ty::None) if !opaque => Some(false),
          Some(_) => Some(true),
          None if opaque => None,
          None => Some(false),
        }
      }
      _ => None,
    }
  }

  /// Why `actual` cannot be called with `positional` positional arguments (`None`: any number)
  /// and these keyword arguments, or `None` if it can, or if that is not known.
  fn call_problem(
    &self,
    actual: &Ty,
    positional: Option<usize>,
    keywords: &[crate::ty::RcStr],
  ) -> Option<String> {
    if self.is_callable(actual) == Some(false) {
      return Some("it is not callable".to_string());
    }
    // The function that runs, and how many leading parameters the call does not fill.
    let (function, skip) = match actual {
      Ty::Function { id, .. } => (*id, 0),
      Ty::BoundMethod { function, .. } => match &**function {
        Ty::Function { id, .. } => (*id, 1),
        _ => return None,
      },
      // What calling such a class runs is not `__init__` alone.
      Ty::Class { id, .. } if self.classes[*id].construction_unknown => return None,
      Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      })
      | Ty::Class { id: class, .. } => {
        let method = if matches!(actual, Ty::Class { .. }) {
          "__init__"
        } else {
          CALL
        };
        match self.class_attribute(*class, method) {
          Some(Ty::Function { id, .. }) => (*id, 1),
          _ => return None,
        }
      }
      _ => return None,
    };
    if self.functions[function].altered {
      return None;
    }
    let def = self.def(function);
    let params = def.params.get(skip..)?;

    let accepted = params
      .iter()
      .filter(|param| param.kind != ParamKind::KeywordOnly)
      .count();
    if let Some(positional) = positional
      && positional > accepted
      && !def.has_varargs
    {
      return Some(format!(
        "it is called with {positional} positional argument(s) but takes {accepted}"
      ));
    }
    for keyword in keywords {
      let takes = params
        .iter()
        .any(|param| param.name == *keyword && param.kind != ParamKind::PositionalOnly);
      if !takes && !def.has_kwargs {
        return Some(format!(
          "it is called with keyword argument `{keyword}`, which it does not take"
        ));
      }
    }
    // A required parameter the call cannot have filled: one beyond the positional arguments
    // that is not passed by keyword either.
    if let Some(positional) = positional {
      let mut unfilled = positional;
      for param in params {
        let by_position = param.kind != ParamKind::KeywordOnly && unfilled > 0;
        if by_position {
          unfilled -= 1;
        } else if !param.has_default && !keywords.iter().any(|keyword| *keyword == param.name) {
          return Some(format!(
            "it is called without `{}`, which it requires",
            param.name
          ));
        }
      }
    }
    None
  }

  /// Checks the calls methods make through `self` against the methods their classes turned
  /// out to have: the number of arguments and the keywords. Run when every class is known.
  ///
  /// The object is an instance of the class or of a subclass, so the method called is the
  /// class's or a subclass's replacement for it. The call is an error if none of those the
  /// project has accepts it. A method that only raises or passes is a placeholder for the
  /// subclasses to fill in, and says nothing about how it is to be called.
  /// Whether method `attr` of an object of one of the classes `family` may have been replaced
  /// on the object: the name is assigned on something other than `self`, or on `self` outside
  /// a method, or by a method of a class the object may also be of (one any of `family`
  /// inherits from), or by a method looked up through its class, which may be handed any
  /// object. A method of another class assigns it on objects of that class only: peewee's
  /// `Table` sets `self._path`, which says nothing of its JSON helpers' `_path` method.
  fn replaced_on_object(&self, attr: &str, family: &[ClassId]) -> bool {
    if !self.assigned_attributes.contains(super::as_written(attr)) {
      return false;
    }
    if self.assigned_not_on_self.contains(super::as_written(attr))
      || self.assigned_on_self_outside_methods.contains(attr)
    {
      return true;
    }
    let related: crate::hash::HashSet<ClassId> = family
      .iter()
      .flat_map(|member| self.classes[*member].mro.iter().copied())
      .collect();
    let unbound = self.unbound.borrow();
    self.functions.iter().enumerate().any(|(id, info)| {
      self.sets_on_first(info, attr)
        && info
          .class
          .is_none_or(|class| related.contains(&class) || unbound.contains(&id))
    })
  }

  /// The method, and its class, whose object `name` holds where a call through it is being
  /// inferred: the function being defined, if `name` is its first parameter (or another name
  /// for it) and still holds what it was given; or, past nested functions and lambdas that
  /// do not bind `name` themselves, the method whose first parameter it is, if that method
  /// never binds it to anything else. Not a decorated method, which may be a `classmethod` or
  /// `staticmethod`, whose first parameter is not the object.
  fn method_of_self(&self, name: &str) -> Option<(FuncId, ClassId)> {
    let mut stack = self.fn_stack.iter().rev();
    let innermost = stack.next()?.func?;
    let binds = |def: &hir::FunctionDef| {
      def.rebinds.iter().any(|bound| bound == name)
        || def
          .locals
          .binary_search_by(|local| local.as_str().cmp(name))
          .is_ok()
    };
    let (method, first) = if self.scope.is_open_param(name) {
      let first = self
        .scope
        .alias_of(name)
        .unwrap_or_else(|| name.to_string());
      (innermost, first)
    } else {
      if binds(self.def(innermost)) {
        return None;
      }
      let mut found = None;
      for ctx in stack {
        let func = ctx.func?;
        let def = self.def(func);
        if def.params.first().is_some_and(|first| first.name == name) {
          if def.on_first.rebound {
            return None;
          }
          found = Some(func);
          break;
        }
        if binds(def) {
          return None;
        }
      }
      (found?, name.to_string())
    };
    let class = self.functions[method].class?;
    let def = self.def(method);
    let on_self = def.params.first().is_some_and(|param| param.name == first);
    let implicit = super::IMPLICIT_CLASS_METHODS.contains(&def.name.as_str());
    // What is found here is proven, so each has to be known, not only named as one that is.
    let on_object = def.decorators.iter().all(|decorator| self.gives_object(def, *decorator));
    (on_self && on_object && !implicit).then_some((method, class))
  }

  pub(super) fn check_self_calls(&mut self) {
    let here = (self.module, self.current);
    for call in std::mem::take(&mut self.self_calls) {
      let class = call.class;
      // `@name.setter`, of something that is not a property: what it gives the body is not known.
      let def = self.def(call.method);
      let exprs = &self.modules[call.module].exprs;
      let accessor = def.decorators.iter().any(|decorator| {
        matches!(exprs[*decorator], Expr::Call { callee, .. } if is_accessor(exprs, def, callee))
      });
      if accessor
        && !matches!(
          self.classes[class].attrs.get(&def.name),
          Some(Ty::Descriptor(DescriptorKind::Property(..), _))
        )
      {
        continue;
      }
      if call.above {
        self.check_super_call(&call);
        continue;
      }
      // Code that is not followed may have had hold of the class or a subclass (a test hands
      // it to a loader): it rarely replaces a method, so what the classes define is taken to
      // be there, and a call none of them takes is a warning.
      let Some(Ty::Function { id, .. }) = self
        .class_attribute_through(class, &call.attr, true)
        .cloned()
      else {
        // Not a plain method of the class: provided by a subclass, set on the object, a
        // property, or something outside the project.
        continue;
      };
      // The object may be of the class or of any subclass, and what that subclass has under
      // the name may come from another of its bases.
      let family: Vec<ClassId> = (0..self.classes.len())
        .filter(|other| self.classes[*other].mro.contains(&class))
        .collect();
      // Where the method called is not known to be one of those:
      let mut unknown =
        // the name is assigned on some object, somewhere, so it may have been replaced on
        // this one;
        self.replaced_on_object(&call.attr, &family)
        // the calling method is also reached through its class, so `self` may be anything;
        || self.unbound.borrow().contains(&call.method)
        // or the class or a subclass is made by a metaclass or from bases that are not
        // listed (which may put another method in its place), has been changed unseen, or
        // answers attribute reads itself. A base outside the project is not by itself a
        // reason: where one could come first, what the class has under the name is not a
        // plain method, which is seen below.
        || family.iter().any(|member| {
          let info = &self.classes[*member];
          (info.construction_unknown && !info.made_by_metaclass)
            || info.replaced
            || info.reads_hooked
        });
      // A metaclass that makes the class may put something else in the method's place. That
      // is unusual: a call the method does not take is likely a mistake, a warning.
      let by_metaclass = family
        .iter()
        .any(|member| self.classes[*member].made_by_metaclass);
      let handed_on = family.iter().any(|member| {
        self.classes[*member]
          .mro
          .iter()
          .any(|base| self.classes[*base].handed_on)
      });
      // Not when the metaclass's own code names the method: it may well be what it puts in
      // the method's place (`namespace["render"] = ...`).
      unknown |= family.iter().any(|member| {
        let info = &self.classes[*member];
        info.made_by_metaclass
          && info.metaclass.is_some_and(|metaclass| {
            self.classes[metaclass]
              .mro
              .iter()
              .any(|class| self.classes[*class].strings.contains(&call.attr))
          })
      });
      let mut candidates: Vec<Ty> = Vec::new();
      let mut plain = !self.replaced_on_object(&call.attr, &family);
      for member in &family {
        match self
          .class_attribute_through(*member, &call.attr, true)
          .cloned()
        {
          Some(found @ Ty::Function { .. }) => {
            if !candidates.contains(&found) {
              candidates.push(found);
            }
          }
          // Something that is not a plain method: what calling it takes is not known.
          _ => {
            unknown = true;
            plain = false;
          }
        }
      }
      // The class's own first: it is the one an error is reported against.
      candidates.sort_by_key(
        |candidate| !matches!(candidate, Ty::Function { id: found, .. } if *found == id),
      );
      let function = |candidate: &Ty| match candidate {
        Ty::Function { id, .. } => *id,
        _ => unreachable!("only functions are candidates"),
      };
      // Each makes a coroutine, whatever its body does. What may have replaced one of them
      // unseen rarely does, and that a coroutine is dropped is not said to be proven.
      if plain
        && candidates
          .iter()
          .all(|candidate| self.makes_coroutines(function(candidate)))
      {
        self.note_dropped_late(call.module, call.call, id);
      }
      // A body that only stands in for one a subclass gives: a docstring, `...`, `pass`, or a
      // `raise`. A body that calls something does work of its own.
      let placeholder = |id: FuncId| {
        let def = self.def(id);
        let exprs = &self.modules[self.functions[id].module].exprs;
        def.is_declaration
          || def.body.iter().all(|stmt| match stmt {
            Stmt::Raise { .. } | Stmt::Pass => true,
            Stmt::Expr(value) => matches!(
              &exprs[*value],
              Expr::Str(_) | Expr::Opaque { .. } | Expr::Unsupported { .. }
            ) && !matches!(&exprs[*value], Expr::Unsupported { calls, .. } if !calls.is_empty())
              && !matches!(&exprs[*value], Expr::Opaque { parts, .. } if !parts.is_empty()),
            _ => false,
          })
      };
      unknown |= candidates.iter().any(|candidate| {
        let id = function(candidate);
        let def = self.def(id);
        // What the class holds is this function, whatever its decorators did (`@wraps(f)`
        // hands back what it is given); a method's own decorators may have made it another.
        (def.is_decorated && !self.takes_object_in_args(id))
          || placeholder(id)
          || (def.params.is_empty() && !def.has_varargs)
      });
      if unknown {
        continue;
      }
      self.current = call.module;
      self.module = &self.modules[call.module];
      if let Some(spread) = call.spread {
        let mut problems = candidates
          .iter()
          .map(|candidate| self.written_out_problem(function(candidate), 1, call.call, spread));
        if let Some(Some(problem)) = problems.next()
          && problems.all(|problem| problem.is_some())
        {
          if by_metaclass {
            self.rests_on = Some(super::METACLASS_NOTE);
          } else if handed_on {
            self.rests_on = Some(super::HANDED_ON_NOTE);
          }
          self.report_written_out(id, problem);
          self.rests_on = None;
        }
        continue;
      }
      let call_args = CallArgs {
        call: call.call,
        args: call.args,
        arg_tys: call.arg_tys,
        keywords: call.keywords,
        keyword_tys: call.keyword_tys,
        handed: Handed::default(),
      };
      // Quietly first: is there one that takes these arguments, and that they suit?
      self.quiet += 1;
      let accepted = candidates
        .iter()
        .any(|candidate| self.late_call_problem(candidate, 1, &call_args).is_none());
      self.quiet -= 1;
      if accepted {
        // What a decorator made of the method, taking anything (`def wrapper(*args,
        // **kwargs)`): what it hands the arguments on to is what takes them or not.
        if let [only] = candidates.as_slice()
          && self.takes_object_in_args(function(only))
        {
          let note = if by_metaclass {
            super::METACLASS_NOTE
          } else if handed_on {
            super::HANDED_ON_NOTE
          } else {
            WRAPPER_NOTE
          };
          self.follow_wrapper(class, only, &call_args, note);
        }
        continue;
      }
      // None does. Said of the class's own method.
      let name = self.def(id).name.clone();
      if by_metaclass {
        self.rests_on = Some(super::METACLASS_NOTE);
      } else if handed_on {
        self.rests_on = Some(super::HANDED_ON_NOTE);
      }
      if self.bind_args(&name, id, 1, &call_args).is_some()
        && let Some(problem) = self.late_call_problem(&candidates[0], 1, &call_args)
      {
        self.report_late_problem(&name, &candidates[0], problem);
      }
      self.rests_on = None;
    }
    (self.module, self.current) = here;
  }

  /// Whether function `id` is given the object it is called through as the first item of its
  /// `*args`, having no parameter for it: the shape of what most decorators make of a method.
  fn takes_object_in_args(&self, id: FuncId) -> bool {
    let def = self.def(id);
    def.params.is_empty() && def.has_varargs
  }

  /// `self.method(...)`, the method `function` what a decorator made of the one the class
  /// defines: followed, given an object declared to be of `class`, and what fails in it
  /// reported where the call is. What it changes is put back.
  fn follow_wrapper(&mut self, class: ClassId, function: &Ty, call_args: &CallArgs<'_>, note: &'static str) {
    let Ty::Function { id, params, .. } = function else {
      return;
    };
    let name = self.def(*id).name.clone();
    let class_ty = Ty::Class {
      id: class,
      name: self.classes[class].name.as_str().into(),
    };
    let saved = self.scope.clone();
    let object = self.object_declared_of(&class_ty);
    let receiver = self.declared_value(&object);
    let span = self.module.span(call_args.call);
    // As a method of an object only declared to be of its class is: a few statements.
    let (((), failures, may_fail), _) = self.with_budget(super::DECLARED_CALL_BUDGET, false, |this| {
      this.as_outermost_call(|this| {
        let _ = this.call_function(&name, *id, params, Some(receiver), call_args);
      })
    });
    self.scope = saved;
    self.rests_on = Some(note);
    self.report_followed(
      span,
      failures,
      may_fail,
      &Followed {
        fails: "this call fails",
        may_fail: "this call may fail",
        how: "following the call",
      },
    );
    self.rests_on = None;
  }

  /// Whether `decorator`, of method `def` of the module being checked, is one that
  /// has the body given the object the method is called on (see [`Self::hands_object_on`]). An
  /// accessor of a property (`@name.setter`) is taken to be one here: see [`is_accessor`].
  fn gives_object(&self, def: &hir::FunctionDef, decorator: ExprId) -> bool {
    let Expr::Call { callee, .. } = self.module.exprs[decorator] else {
      return false;
    };
    if is_accessor(&self.module.exprs, def, callee) {
      return true;
    }
    if let Expr::Name(name) = &self.module.exprs[callee]
      && name == "property"
      && self.scope.lookup(name).is_none()
    {
      return !self.module.bound_names.contains(name);
    }
    self.hands_object_on(self.current, callee, &|name| self.peek_name(name))
  }

  /// What the body of method `def`, of module `module`, is given first where the method is called on
  /// an object, as its decorators say: `classmethod` gives it the class, `staticmethod` nothing of
  /// its own, and those that only change how it is called or read the object. `None` where one of
  /// them is not known.
  pub(super) fn body_given(&self, def: &hir::FunctionDef, module: usize) -> Option<BodyGiven> {
    let exprs = &self.modules[module].exprs;
    let mut given = Some(BodyGiven::Object);
    for decorator in &def.decorators {
      let Expr::Call { callee, .. } = exprs[*decorator] else {
        return None;
      };
      let name = match &exprs[callee] {
        Expr::Name(name) => name,
        _ if is_accessor(exprs, def, callee) => continue,
        Expr::Attribute { attr, .. } => attr,
        _ => {
          given = None;
          continue;
        }
      };
      match name.as_str() {
        // Whatever the others make of it.
        "classmethod" => return Some(BodyGiven::Class),
        "staticmethod" => return Some(BodyGiven::Nothing),
        "property" | "cached_property" | "abstractmethod" | "contextmanager" | "asynccontextmanager" | "override"
        | "final" => {}
        _ => given = None,
      }
    }
    given
  }

  /// Where `callee` is `super().attr`, or `super(C, name).attr`, in a method of `C`: the name of the
  /// object, and `attr`.
  fn named_in_super(&self, callee: ExprId) -> Option<(&'m String, &'m str)> {
    let module = self.module;
    let Expr::Attribute { object, attr } = &module.exprs[callee] else {
      return None;
    };
    let Expr::Call { callee, args, keywords, .. } = &module.exprs[*object] else {
      return None;
    };
    if !keywords.is_empty() || !self.names_builtin(*callee, "super") {
      return None;
    }
    let func = self.fn_stack.last()?.func?;
    match args.as_slice() {
      [] => Some((&self.def(func).params.first()?.name, attr)),
      [class, object] => {
        let Expr::Name(name) = &module.exprs[*object] else {
          return None;
        };
        let (_, own) = self.method_of_self(name)?;
        let is_own = match (self.peek_class(*class), &module.exprs[*class]) {
          (Some(Ty::Class { id, .. }), _) => id == own,
          // Not bound yet where its body is gone through.
          (_, Expr::Name(class)) => *class == self.classes[own].name && !self.def(func).locals.contains(class),
          _ => false,
        };
        is_own.then_some((name, attr.as_str()))
      }
      _ => None,
    }
  }

  /// Checks `call`, made through `super()`, against the methods it may reach: of each class the
  /// object may be of, the first after the one the call is in, in that class's order, to define the
  /// name (Library Reference, `super`). What the object has of its own is not looked at. Where a
  /// class of the standard library is among the bases, its method may come first as well. It is an
  /// error if none of them takes the call. Nothing is said where one may be `object`'s: such a class
  /// may be written to be one of several bases.
  fn check_super_call(&mut self, call: &SelfCall<'m>) {
    let family: Vec<ClassId> = (0..self.classes.len())
      .filter(|other| self.classes[*other].mro.contains(&call.class))
      .collect();
    let mut methods: Vec<Ty> = Vec::new();
    let mut library: Vec<u32> = Vec::new();
    for member in &family {
      let info = &self.classes[*member];
      if info.replaced || (info.construction_unknown && !info.made_by_metaclass) {
        return;
      }
      let Some(at) = info.mro.iter().position(|each| *each == call.class) else {
        return;
      };
      let mut reached = false;
      for (index, base) in info.mro.iter().enumerate() {
        let base = &self.classes[*base];
        if base.replaced || base.set_by_name {
          return;
        }
        if index > at
          && let Some(found) = base.attrs.get(&call.attr)
        {
          let Ty::Function { id, .. } = found else {
            return;
          };
          // What a decorator made of it is what the class has: this is the function itself. One whose
          // body is `...` runs as any other.
          let def = self.def(*id);
          if def.params.is_empty() && !def.has_varargs {
            return;
          }
          if !methods.contains(found) {
            methods.push(found.clone());
          }
          reached = true;
          break;
        }
        let Some(listed) = &base.library_bases else {
          return;
        };
        for id in listed {
          match self.stdlib.class_defines_itself(*id, &call.attr) {
            Some(true) => {
              if !library.contains(id) {
                library.push(*id);
              }
              reached = true;
            }
            Some(false) => {}
            None => return,
          }
        }
      }
      if !reached {
        return;
      }
    }
    (self.module, self.current) = (&self.modules[call.module], call.module);
    if let Some(spread) = call.spread {
      // What a class of the standard library takes, with something unpacked, is not checked.
      if !library.is_empty() {
        return;
      }
      let function = |method: &Ty| match method {
        Ty::Function { id, .. } => *id,
        _ => unreachable!("only functions are found"),
      };
      let mut problems = methods
        .iter()
        .map(|method| (function(method), self.written_out_problem(function(method), 1, call.call, spread)));
      if let Some((id, Some(problem))) = problems.next()
        && problems.all(|(_, problem)| problem.is_some())
      {
        if family.iter().any(|member| self.classes[*member].made_by_metaclass) {
          self.rests_on = Some(super::METACLASS_NOTE);
        } else if family
          .iter()
          .any(|member| self.classes[*member].mro.iter().any(|base| self.classes[*base].handed_on))
        {
          self.rests_on = Some(super::HANDED_ON_NOTE);
        }
        self.report_written_out(id, problem);
        self.rests_on = None;
      }
      return;
    }
    let keywords: Vec<&str> = call.keywords.iter().map(|(keyword, _)| keyword.as_str()).collect();
    let mut refused = None;
    for id in library {
      let Some((name, signatures)) = self.stub_method(id, &call.attr) else {
        return;
      };
      for (def, skip) in signatures.iter() {
        match stub_binding(def, *skip, call.args.len(), &keywords) {
          Ok(_) => return,
          Err(why) => {
            refused.get_or_insert((name.clone(), why));
          }
        }
      }
    }
    let call_args = CallArgs {
      call: call.call,
      args: call.args,
      arg_tys: call.arg_tys.clone(),
      keywords: call.keywords,
      keyword_tys: call.keyword_tys.clone(),
      handed: Handed::default(),
    };
    self.quiet += 1;
    let accepted = methods
      .iter()
      .any(|method| self.late_call_problem(method, 1, &call_args).is_none());
    self.quiet -= 1;
    if accepted {
      return;
    }
    let by_metaclass = |class: &ClassId| self.classes[*class].made_by_metaclass;
    if family.iter().any(by_metaclass) {
      self.rests_on = Some(super::METACLASS_NOTE);
    } else if family.iter().any(|member| self.classes[*member].mro.iter().any(|base| self.classes[*base].handed_on)) {
      self.rests_on = Some(super::HANDED_ON_NOTE);
    }
    match (methods.first().cloned(), refused) {
      (Some(method @ Ty::Function { id, .. }), _) => {
        let name = self.def(id).name.clone();
        if self.bind_args(&name, id, 1, &call_args).is_some()
          && let Some(problem) = self.late_call_problem(&method, 1, &call_args)
        {
          self.report_late_problem(&name, &method, problem);
        }
      }
      (_, Some((name, (rule, reason)))) => {
        let span = self.module.span(call.call);
        self.report_stub_rejects(&name, rule, &reason, span);
      }
      _ => {}
    }
    self.rests_on = None;
  }

  /// The signatures of method `attr` of the standard library class the value `id` stands for, each
  /// with how many of its parameters come before the arguments, and what it is called.
  fn stub_method(&self, id: u32, attr: &str) -> Option<(String, Signatures)> {
    let item = self.stdlib.get(id);
    let StubItem::Class { name, source, class, .. } = &*item else {
      return None;
    };
    let crate::stubs::InstanceMember::Method(StubItem::Function { signatures, skips_first, .. }) =
      self.stdlib.instance_member(source, class, attr)
    else {
      return None;
    };
    Some((format!("{name}.{attr}"), widest_first(signatures, skips_first)))
  }

  /// What stops function `candidate`, after its first `skip` parameters (a method's `self`),
  /// taking a call checked once the module has run: an argument that does not provide what
  /// the function requires of it on every path. Also something, with nothing to say, if the
  /// arguments do not fit the parameters at all; `bind_args` reports that.
  fn late_call_problem(
    &mut self,
    candidate: &Ty,
    skip: usize,
    call: &CallArgs<'_>,
  ) -> Option<LateProblem> {
    let Ty::Function { id, params, .. } = candidate else {
      return None;
    };
    let def = self.def(*id);
    let name = def.name.clone();
    let Some(binding) = self.bind_args(&name, *id, skip, call) else {
      return Some(LateProblem {
        arg: call.call,
        arg_ty: Ty::External,
        param: 0,
        reason: String::new(),
        note: None,
      });
    };
    // A body that does not run at the call (a coroutine's), or that rested on a class that
    // has changed since, requires nothing here. A generator's runs when it is gone through,
    // which is what it is made for: what it requires is said, as a warning.
    let run_through = self.run_through.contains(&(self.current, call.call));
    let generator = def.is_deferred && def.is_generator && !run_through;
    if (def.is_deferred && !def.is_generator) || !self.requirements_hold(*id) {
      return None;
    }
    for (index, bound) in binding.params.iter().enumerate() {
      let Some((arg, arg_ty)) = bound else {
        continue;
      };
      let Some((_, constraint)) = params.get(index + skip) else {
        continue;
      };
      let param = &def.params[index + skip];
      // As for a call followed where it is made: what rests on a stub is a warning.
      self.relied_on_stub.set(false);
      self.relied_on_element.set(false);
      let violation = self.constraint_violation(arg_ty, constraint);
      let on_stub = self.relied_on_stub.replace(false);
      let on_element = self.relied_on_element.replace(false) && !self.written_with_element(*arg);
      if on_stub && param.annotation.is_some() {
        continue;
      }
      let note = if generator {
        Some((GENERATOR_NOTE, false))
      } else if self.functions[*id].stub_constrained.contains(&param.name) {
        Some((super::STUB_SIGNATURE_NOTE, true))
      } else if on_stub {
        Some((super::STUB_CLASS_NOTE, true))
      } else if on_element {
        Some((ELEMENT_NOTE, false))
      } else {
        None
      };
      if let Some(reason) = violation {
        return Some(LateProblem {
          arg: *arg,
          arg_ty: arg_ty.clone(),
          param: index + skip,
          reason,
          note,
        });
      }
    }
    None
  }

  /// A method called through `object`, declared to be of its class: the object may be of a
  /// subclass, whose method is another, whatever has been written into it. The arguments are
  /// checked against this one, after the first `skip` parameters, as a warning; what it does is
  /// not taken to happen. `hands_object`: it is given the object itself, as a method is.
  fn call_through_declared(
    &mut self,
    object: &Ty,
    id: FuncId,
    skip: usize,
    hands_object: bool,
    call_args: &CallArgs<'_>,
  ) -> Ty {
    // Kept, once handed on, as one of its class: what it has may have been replaced there.
    match self.scope.heap.kept_after_handed_on(object) {
      true => self.note_perhaps_hidden(object),
      false => self.relied_on_declared.set(true),
    }
    let name = self.def(id).name.clone();
    if let Some(binding) = self.bind_args(&name, id, skip, call_args) {
      self.check_declared_params(id, skip, &binding);
    }
    crate::heap::giving_up_because(
      || format!("handed to `{name}`, a method of an object only declared to be of its class"),
      || {
        self.run_unseen(id);
        self.escape_args(call_args);
        // A method is handed the object as its first argument, and may change what the
        // objects it holds hold. Its own methods are what is run here, as far as it is known.
        if hands_object {
          // Each object it may be stays one of its class.
          let one = |member: &Ty| match member.undeclared().0 {
            Ty::Ref(itself) => Some(itself.id),
            _ => None,
          };
          let itself: Vec<crate::ty::ObjId> = match object.undeclared().0 {
            Ty::Union(members) => members.iter().filter_map(one).collect(),
            _ => one(object).into_iter().collect(),
          };
          for reached in self.scope.heap.reachable(object) {
            if !itself.contains(&reached.id) {
              self.scope.heap.lose(reached);
            }
          }
        }
      },
    );
    let def = self.def(id);
    if !def.is_coroutine {
      return self.unfollowed_result(id, &Ty::External);
    }
    // It has run, as far as is known, where it is awaited here; what it is declared to
    // return is what the `await` gives.
    let returned = match &def.returns {
      Some(annotation) => self.resolve(self.functions[id].module, annotation),
      None => Ty::External,
    };
    if self.awaited_call == Some((self.current, call_args.call)) {
      self.awaited_followed = true;
      return self.declared_value(&returned);
    }
    self.coroutine_made = Some((self.current, call_args.call, def.name.clone()));
    let made = self.coroutine_of(returned);
    self.declared_value(&made)
  }

  /// Reports `problem`, found by [`Self::late_call_problem`] in a call to `candidate`.
  fn report_late_problem(&mut self, name: &str, candidate: &Ty, problem: LateProblem) {
    let Ty::Function { id, params, .. } = candidate else {
      return;
    };
    let def = self.def(*id);
    let param = &def.params[problem.param];
    let message = format!(
      "`{}` cannot be passed as `{}`: {}",
      self.show(&problem.arg_ty),
      param.name,
      problem.reason
    );
    let span = self.module.span(problem.arg);
    let diagnostic = match problem.note {
      Some((note, true)) => Diagnostic::new(Rule::MaybeDuckConstraint, message, span).with_types_note(note),
      Some((note, false)) => Diagnostic::new(Rule::MaybeDuckConstraint, message, span).with_note(note),
      None => Diagnostic::new(Rule::DuckConstraint, message, span),
    };
    let label = format!(
      "`{name}` requires `{}` to be `{}`",
      param.name, params[problem.param].1
    );
    self.report(diagnostic.with_label_in(self.file_of(*id), param.span, label));
  }

  /// Matches the call's arguments to the parameters of `func` after the first `skip` (a bound
  /// `self`), as Python does. Reports and returns `None` when they do not fit.
  fn bind_args(
    &mut self,
    callee_name: &str,
    func: FuncId,
    skip: usize,
    call: &CallArgs<'_>,
  ) -> Option<Binding> {
    // Whether the arguments fit the parameters depends on which function is called, not on
    // what the arguments are: it rests on an annotation only if finding the function did.
    let arguments_relied = self.relied_on_declared.replace(self.callee_relied);
    let binding = self.bind_args_to(callee_name, func, skip, call);
    let relied = self.relied_on_declared.get();
    self.relied_on_declared.set(arguments_relied || relied);
    binding
  }

  fn bind_args_to(
    &mut self,
    callee_name: &str,
    func: FuncId,
    skip: usize,
    call: &CallArgs<'_>,
  ) -> Option<Binding> {
    let module = self.module;
    let def = self.def(func);
    // A method written without a parameter for the object (`def method(*args)`) is given it as its
    // first positional argument all the same (3.2, "Instance methods").
    let params = def.params.get(skip..).unwrap_or_default();
    let unplaced = skip.saturating_sub(def.params.len());
    let mut bound: Vec<Bound> = vec![None; params.len()];
    let mut extra_keywords = Vec::new();

    let positional: Vec<usize> = (0..params.len())
      .filter(|i| params[*i].kind != ParamKind::KeywordOnly)
      .collect();
    let given = call.args.len() + call.handed.positional.len() + unplaced;
    if given > positional.len() && !def.has_varargs {
      let required = positional
        .iter()
        .filter(|i| !params[**i].has_default)
        .count();
      let expected = if required == positional.len() {
        format!("{required}")
      } else {
        format!("{required} to {}", positional.len())
      };
      self.report(
        Diagnostic::new(
          Rule::Arity,
          format!(
            "`{callee_name}` takes {expected} positional argument(s) but {given} were given",
          ),
          module.span(call.call),
        )
        .with_label_in(self.file_of(func), def.name_span, "defined here"),
      );
      return None;
    }
    // Extra positional arguments, if any, go to `*args`.
    for ((arg, ty), index) in call.positional().zip(&positional) {
      bound[*index] = Some((arg, ty.clone()));
    }

    for (name, arg, ty) in call.keyword_args() {
      let index = params
        .iter()
        .position(|param| param.name == *name && param.kind != ParamKind::PositionalOnly);
      let problem = match index {
        Some(index) if bound[index].is_some() => {
          format!("`{callee_name}` got multiple values for argument `{name}`")
        }
        Some(index) => {
          bound[index] = Some((arg, ty.clone()));
          continue;
        }
        None if def.has_kwargs => {
          extra_keywords.push((name.to_string(), ty.clone()));
          continue;
        }
        None => format!("`{callee_name}` got an unexpected keyword argument `{name}`"),
      };
      self.report(
        Diagnostic::new(Rule::KeywordArgument, problem, module.span(arg)).with_label_in(
          self.file_of(func),
          def.name_span,
          "defined here",
        ),
      );
      return None;
    }

    // A keyword that may be passed. Where it is not, a parameter without a default is
    // missing, and the call raises: where it goes on, the parameter was given it. Where it
    // is passed twice, or names no parameter, the call raises too, on that path only.
    let mut maybe = Vec::new();
    let mut extra_maybe = Vec::new();
    for (name, ty) in &call.handed.maybe_keywords {
      // Under any name: any parameter not given a value may be given this one.
      if name == ANY_KEYWORD {
        for (index, param) in params.iter().enumerate() {
          if bound[index].is_none() && param.kind != ParamKind::PositionalOnly {
            bound[index] = Some((call.call, ty.clone()));
            if param.has_default {
              maybe.push(index);
            }
          }
        }
        if def.has_kwargs {
          extra_maybe.push((name.clone(), ty.clone()));
        }
        continue;
      }
      let index = params
        .iter()
        .position(|param| param.name == *name && param.kind != ParamKind::PositionalOnly);
      match index {
        Some(index) if bound[index].is_none() => {
          bound[index] = Some((call.call, ty.clone()));
          if params[index].has_default {
            maybe.push(index);
          }
        }
        Some(_) => {}
        None if def.has_kwargs => extra_maybe.push((name.clone(), ty.clone())),
        None => {}
      }
    }

    // Items of a number not known (6.3.4): each positional parameter still without a value may
    // be given one. Where there were too few, one without a default is missing, and the call
    // raises: where it goes on, it was given one. One with a default may keep it.
    if let Some(rest) = &call.handed.rest {
      for index in positional.iter().skip(given) {
        if bound[*index].is_none() {
          bound[*index] = Some((call.call, rest.clone()));
          if params[*index].has_default {
            maybe.push(*index);
          }
        }
      }
    }
    let missing: Vec<String> = params
      .iter()
      .zip(&bound)
      .filter(|(param, bound)| !param.has_default && bound.is_none())
      .map(|(param, _)| format!("`{}`", param.name))
      .collect();
    if !missing.is_empty() {
      self.report(
        Diagnostic::new(
          Rule::MissingArgument,
          format!(
            "`{callee_name}` is missing required argument(s): {}",
            missing.join(", ")
          ),
          module.span(call.call),
        )
        .with_label_in(self.file_of(func), def.name_span, "defined here"),
      );
      return None;
    }
    let extra_positional = call
      .positional()
      .skip(positional.len())
      .map(|(_, ty)| ty.clone())
      .collect();
    Some(Binding {
      params: bound,
      extra_positional,
      extra_keywords,
      maybe,
      extra_maybe,
      rest: call.handed.rest.clone().filter(|_| def.has_varargs),
    })
  }

  /// Calls `func` with `call`'s arguments (after `receiver`, for a method). Returns the returned
  /// type and the function's frame on return, or why the body was not evaluated.
  /// Reports `arg`, whose value is `arg_ty`, passed as `param` of function `func`, where the
  /// parameter is declared to be what the value cannot be (`type::annotation`).
  fn check_declared_param(&mut self, func: FuncId, param: &hir::Param, arg: ExprId, arg_ty: &Ty) {
    let Some(annotation) = &param.annotation else {
      return;
    };
    let declared = self.resolve_param(self.functions[func].module, param, annotation);
    if !self.reads_declared_any(arg) && self.fits(arg_ty, &declared) == Some(false) {
      let message = format!(
        "`{}` is passed as `{}`, which is declared `{annotation}`",
        self.show(arg_ty),
        param.name
      );
      self.report(
        Diagnostic::new(Rule::Annotation, message, self.module.span(arg)).with_label_in(
          self.file_of(func),
          param.span,
          format!("`{}` is declared here", param.name),
        ),
      );
    }
  }

  /// [`TyCheck::check_declared_param`] for each argument `binding` certainly passes to a
  /// parameter of function `func`, after the first `skip`.
  fn check_declared_params(&mut self, func: FuncId, skip: usize, binding: &Binding) {
    let def = self.def(func);
    let Some(params) = def.params.get(skip..) else {
      return;
    };
    for (index, (param, bound)) in params.iter().zip(&binding.params).enumerate() {
      let Some((arg, arg_ty)) = bound else {
        continue;
      };
      if binding.maybe.contains(&index) {
        continue;
      }
      self.check_declared_param(func, param, *arg, arg_ty);
    }
  }

  fn call_function(
    &mut self,
    callee_name: &str,
    func: FuncId,
    constraints: &[(String, Ty)],
    receiver: Option<Ty>,
    call: &CallArgs<'_>,
  ) -> Result<(Ty, Frame), Skipped> {
    let module = self.module;
    let def = self.def(func);
    self.generated = None;
    self.skipped_because = "it could not be followed";
    if self.functions[func].altered || self.functions[func].replaced {
      self.skipped_because = "the function was replaced or changed in a way not followed";
      return Err(Skipped::NotRun);
    }
    let skip = usize::from(receiver.is_some());
    // A method without a parameter for the object (`def method(*args)`) is given it as its
    // first positional argument all the same (3.2, "Instance methods"): the first item of
    // `*args`. Without `*args`, the call raises.
    let unplaced = def.params.len() < skip;
    if unplaced && !def.has_varargs {
      self.bind_args(callee_name, func, skip, call);
      return Err(Skipped::Rejected);
    }
    // Where the parameters the arguments go to start.
    let from = skip.min(def.params.len());
    let Binding {
      params: bound,
      mut extra_positional,
      extra_keywords,
      maybe,
      extra_maybe,
      rest,
    } = self
      .bind_args(callee_name, func, skip, call)
      .ok_or(Skipped::Rejected)?;
    // The parameters given positional arguments.
    let positional: Vec<(&str, ExprId)> = def.params[from..]
      .iter()
      .zip(&bound)
      .filter_map(|(param, bound)| {
        let (arg, _) = bound.as_ref()?;
        call
          .args
          .contains(arg)
          .then_some((param.name.as_str(), *arg))
      })
      .collect();
    self.check_swapped(callee_name, &positional);

    let mut ok = true;
    // What the body requires is not required by a call that does not run it (a generator or
    // coroutine function), nor known any more if a class it relied on has changed since.
    // A generator's body runs when the generator is gone through, if it is: what it requires
    // is then a warning, and not passed on to the caller's own parameters.
    // Unless that is where it is made, and to the end: then it is as a call that runs it.
    let later = def.is_generator && !self.run_through.contains(&(self.current, call.call));
    let required = (!def.is_deferred || def.is_generator) && self.requirements_hold(func);
    if required && !later {
      // Whatever this call's requirements are inferred to mean for the caller's own
      // parameters rests on the same classes.
      let relied_on: Vec<usize> = self.functions[func]
        .relied_on
        .iter()
        .map(|(class, _)| *class)
        .collect();
      self.note_consulted(&relied_on);
      let mut functions = self.consulted_functions.borrow_mut();
      functions.push(func);
      functions.extend(&self.functions[func].relied_on_functions);
    }
    let checked = def.params[from..].iter().zip(&constraints[from..]);
    for (index, ((param, (_, constraint)), bound)) in checked.zip(&bound).enumerate() {
      let Some((arg, arg_ty)) = bound else {
        continue;
      };
      // What may not be passed at all is not proven to be passed.
      if maybe.contains(&index) {
        continue;
      }
      // Gone through there, perhaps more than once: so it is here, for one of our own
      // parameters; and an iterator given there gives nothing the second time.
      if !later {
        let again = self.functions[func].gone_again.contains(&param.name);
        if let Expr::Name(name) = &module.exprs[*arg] {
          if again
            && let Some((own, _)) = self.scope.note_gone_through(name, false)
            && let Some(ctx) = self.fn_stack.last_mut()
          {
            ctx.gone_again.insert(own);
          }
          if self.functions[func].gone_through.contains(&param.name) {
            self.go_through(name, *arg, true);
          }
        }
        if again && may_be_iterator(arg_ty) {
          let message = format!(
            "`{}` is an iterator, which gives each item once, and `{callee_name}` goes through `{}` more than once: the second time, it gets nothing",
            self.show(arg_ty),
            param.name
          );
          let diagnostic = Diagnostic::new(Rule::ExhaustedIterator, message, module.span(*arg)).with_label_in(
            self.file_of(func),
            param.span,
            format!("`{}` is gone through more than once", param.name),
          );
          self.report(diagnostic);
        }
      }
      // Proven first: what the body does with the parameter.
      let mut proven = false;
      if required {
        // Handing one of our own parameters to the callee: its requirements become ours.
        if !later && let (Expr::Name(name), Ty::Duck(required)) = (&module.exprs[*arg], constraint)
        {
          self.scope.propagate_constraint(name, required);
          // What rests on a stub there rests on it here.
          if self.functions[func].stub_constrained.contains(&param.name)
            && let Some(ctx) = self.fn_stack.last_mut()
          {
            ctx.stub_constrained.insert(name.clone());
          }
        }
        let stub_based = self.functions[func].stub_constrained.contains(&param.name);
        // Whether what is found rests on a stub's list of what an object of the standard
        // library, or a builtin value, has.
        self.relied_on_stub.set(false);
        self.found_never_has.set(false);
        self.relied_on_element.set(false);
        let violation = self.constraint_violation(arg_ty, constraint);
        let on_stub = self.relied_on_stub.replace(false);
        let on_element = self.relied_on_element.replace(false) && !self.written_with_element(*arg);
        // Not proven: what the parameter is declared to be is said instead, if it is.
        let violation = violation.filter(|_| !(on_stub && param.annotation.is_some()));
        if let Some(reason) = violation {
          proven = !on_stub && !on_element;
          let message = format!(
            "`{}` cannot be passed as `{}`: {reason}",
            self.show(arg_ty),
            param.name
          );
          let mut of_stdlib = false;
          let mut diagnostic = if later {
            Diagnostic::new(Rule::MaybeDuckConstraint, message, module.span(*arg))
              .with_note(GENERATOR_NOTE)
          } else if stub_based {
            Diagnostic::new(Rule::MaybeDuckConstraint, message, module.span(*arg))
              .with_types_note(super::STUB_SIGNATURE_NOTE)
          } else if on_stub {
            Diagnostic::new(Rule::MaybeDuckConstraint, message, module.span(*arg))
              .with_types_note(super::STUB_CLASS_NOTE)
          } else if on_element {
            Diagnostic::new(Rule::MaybeDuckConstraint, message, module.span(*arg))
              .with_note(ELEMENT_NOTE)
          } else if self.raises_own_into_handler(func) {
            // What the function raises on purpose may be what it does with this argument (`if
            // obj is None: raise LookupError(...)`), into a handler here that catches it: the call
            // is followed, and what it does found there.
            continue;
          } else {
            ok = false;
            // As for one read there: see `TyCheck::report_stub_lacks`.
            of_stdlib = self.found_never_has.get();
            Diagnostic::new(Rule::DuckConstraint, message, module.span(*arg))
          };
          diagnostic = diagnostic.with_label_in(
            self.file_of(func),
            param.span,
            format!(
              "`{callee_name}` requires `{}` to be `{constraint}`",
              param.name
            ),
          );
          self.missing_for_now = of_stdlib;
          self.report(diagnostic);
          self.missing_for_now = false;
        }
      }
      // Then against what the parameter is declared to be, which Python does not enforce.
      if !proven {
        self.check_declared_param(func, param, *arg, arg_ty);
      }
    }
    if !ok {
      return Err(Skipped::Rejected);
    }

    if def.is_deferred && !def.is_generator {
      // The call only creates a coroutine (or an asynchronous generator); the body runs later,
      // if at all. Awaited where it is made (`await f(x)`), a coroutine's runs then, and what
      // it returns is what awaiting gives.
      if !def.is_coroutine || self.awaited_call != Some((self.current, call.call)) {
        return Err(Skipped::Deferred);
      }
      self.awaited_followed = true;
    }
    // `...` for a body, and a declared return: it says what the function gives, not how.
    if def.is_declaration && def.returns.is_some() {
      return Err(Skipped::Declared);
    }

    // What tests found of the objects given by name, by the parameter each goes to.
    let class_tests: Vec<(String, Vec<(usize, bool)>)> = def.params[from..]
      .iter()
      .zip(&bound)
      .enumerate()
      .filter_map(|(index, (param, bound))| {
        let (arg, _) = bound.as_ref()?;
        if maybe.contains(&index) {
          return None;
        }
        let Expr::Name(name) = &module.exprs[*arg] else {
          return None;
        };
        let found = self.scope.class_tests(name);
        (!found.is_empty()).then(|| (param.name.to_string(), found.to_vec()))
      })
      .collect();
    let mut arg_tys: Vec<Ty> = Vec::new();
    match receiver {
      Some(receiver) if unplaced => extra_positional.insert(0, receiver),
      receiver => arg_tys.extend(receiver),
    }
    // A default is an expression of the module the function is defined in.
    let caller = (self.module, self.current);
    self.current = self.functions[func].module;
    self.module = &self.modules[self.current];
    for (index, (param, bound)) in def.params[from..].iter().zip(bound).enumerate() {
      arg_tys.push(match (bound, param.default) {
        (Some((_, ty)), Some(default)) if maybe.contains(&index) => {
          Ty::union([ty, self.default_ty(func, from + index, default)])
        }
        (Some((_, ty)), _) => ty,
        (None, Some(default)) => self.default_ty(func, from + index, default),
        (None, None) => Ty::External,
      });
    }
    (self.module, self.current) = caller;
    // `*args` given items of a number not known: a tuple of them, its length not known.
    let unknown_length = rest.is_some();
    if let Some(rest) = rest {
      let element = Ty::union(
        extra_positional
          .drain(..)
          .chain(std::iter::once(rest))
          .collect::<Vec<Ty>>(),
      );
      extra_positional.push(Ty::TupleOf(Box::new(element)));
    }
    if def.is_generator {
      // The call only creates a generator; the body runs later, if at all.
      self.varargs_unknown_length = unknown_length;
      self.generated =
        self.generator_elements(func, arg_tys, extra_positional, extra_keywords, extra_maybe);
      self.varargs_unknown_length = false;
      return Err(Skipped::Deferred);
    }
    // A call from code not itself in a call is put back as it was if its budget runs out, and
    // then taken whole from the summary.
    let top = self.call_depth == 0;
    let before = top.then(|| self.scope.clone());
    let ran_before = self.modules_run.len();
    if top {
      self.restoring += 1;
      self.released_in_call.clear();
    }
    self.cut = None;
    self.summarized = None;
    let handed = (arg_tys.clone(), extra_positional.clone(), {
      let mut keywords = extra_keywords.clone();
      keywords.extend(extra_maybe.iter().cloned());
      keywords
    });
    self.varargs_unknown_length = unknown_length;
    self.entry_class_tests = class_tests;
    let followed = self.eval_call(func, arg_tys, extra_positional, extra_keywords, extra_maybe);
    self.entry_class_tests = Vec::new();
    self.varargs_unknown_length = false;
    if top {
      self.restoring -= 1;
    }
    if let Some(followed) = followed {
      return Ok(followed);
    }
    let cut = self.cut.take();
    let (args, positional, keywords) = handed;
    match cut {
      // Cut short by its own budget: what it did so far is not what the call does.
      Some(Cut::RanOut) if top => {
        // What was handed to code not followed on the way was not yet: were it left so, what it
        // changes would not be given up on when the call is handled whole.
        for id in std::mem::take(&mut self.released_in_call) {
          self.functions[id].released = false;
        }
        match before {
          Some(before) => self.put_back_scope(before, ran_before),
          None => self.unrun_modules(ran_before),
        }
        if self.exhausted {
          // A budget around it ran out too: it is handled whole, as code not followed.
          self.skipped_because = "the limit on work of what it is in ran out too";
          return Err(Skipped::NotRun);
        }
      }
      // Part of a call that is put back and handled whole.
      Some(Cut::RanOut | Cut::Unwinding) if self.restoring > 0 => {
        return Err(Skipped::Unwinding);
      }
      Some(Cut::Limit) => {}
      cut => {
        self.skipped_because = match cut {
          Some(Cut::RanOut) => "its limit on work ran out, inside a call that is then taken whole",
          Some(Cut::Unwinding) => "a limit on work around it had run out",
          _ => "it could not be followed",
        };
        return Err(Skipped::NotRun);
      }
    }
    // Going through a body once more with its parameters as they are declared: what this one does
    // is taken to be anything at all. Summaries are most of the work there otherwise.
    if self.as_declared {
      self.skipped_because = "the limit on work with parameters as they are declared ran out";
      return Err(Skipped::NotRun);
    }
    match self.apply_summary(func, args, &positional, &keywords) {
      Some(returned) => {
        self.summarized = Some(returned);
        Err(Skipped::Summarized)
      }
      // Why is said where the summary gave up.
      None => Err(Skipped::NotRun),
    }
  }

  /// What the generator that function `func` makes from these arguments gives when gone
  /// through, if its body can be followed to every `yield`. The body is followed on a copy
  /// of the state, which is then dropped: nothing it does has happened yet.
  fn generator_elements(
    &mut self,
    func: FuncId,
    args: Vec<Ty>,
    extra_positional: Vec<Ty>,
    extra_keywords: Vec<(String, Ty)>,
    extra_maybe: Vec<(String, Ty)>,
  ) -> Option<Ty> {
    let before = self.scope.clone();
    // The body runs when the generator is gone through, by when anything that exists now
    // may hold something else: as for a definition, nothing it holds is known. Unless it is
    // gone through at once.
    if !std::mem::take(&mut self.generator_now) {
      { let kept = self.unchanged_here(); self.scope.forget_values(&self.rebound_here(), &kept, &self.steady_names[self.current]); }
      self.scope.handling_floor = self.handling;
    }
    self.quiet += 1;
    self.conditional += 1;
    self.yielded = None;
    let ran = self
      .eval_call(func, args, extra_positional, extra_keywords, extra_maybe)
      .is_some();
    self.conditional -= 1;
    self.quiet -= 1;
    let yielded = self.yielded.take().filter(|_| ran);
    let yielded = yielded.map(|ty| self.scope.heap.detach(&ty));
    self.scope = before;
    yielded
  }

  /// The default value of parameter `index` of function `func`: what its `def` gave it when it
  /// ran (8.7), kept where it holds no object in the store; else a literal, which is the same
  /// wherever it is evaluated; else not known.
  fn default_ty(&mut self, func: FuncId, index: usize, default: ExprId) -> Ty {
    if let Some(Some(kept)) = self.functions[func].defaults.get(index) {
      return kept.clone();
    }
    let is_literal = |expr: &Expr| {
      matches!(
        expr,
        Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) | Expr::None
      )
    };
    let exprs = &self.module.exprs;
    let literal = match &exprs[default] {
      Expr::Unary { operand, .. } => is_literal(&exprs[*operand]),
      expr => is_literal(expr),
    };
    if literal {
      self.infer_expr(default)
    } else {
      Ty::External
    }
  }

  /// Evaluates the body of `func` with each parameter bound to the type in `args`. Returns the
  /// returned type and the function's frame on return, or `None` when the depth limit is hit.
  /// Calls function `func` with these values as its positional arguments, for a call that is
  /// not written in the source (a decorator being applied). `None` if they do not fit or the
  /// body is not evaluated.
  pub(super) fn call_value(&mut self, func: FuncId, args: Vec<Ty>) -> Option<Ty> {
    let def = self.def(func);
    // A coroutine function runs only where it is awaited.
    let awaited = std::mem::replace(&mut self.awaiting_value, false);
    if def.is_deferred && !(awaited && def.is_coroutine) {
      return None;
    }
    let positional = def
      .params
      .iter()
      .filter(|param| param.kind != ParamKind::KeywordOnly)
      .count();
    // Values beyond the named parameters go to `*args`.
    let fits = (args.len() <= positional || def.has_varargs)
      && def.params.iter().enumerate().all(|(index, param)| {
        param.has_default || (index < args.len() && param.kind != ParamKind::KeywordOnly)
      });
    if !fits {
      return None;
    }
    let mut args = args;
    let extra = args.split_off(args.len().min(positional));
    self.cut = None;
    let followed = self
      .eval_call(func, args.clone(), extra.clone(), Vec::new(), Vec::new())
      .map(|(ret, _)| ret);
    // Stopped by a limit on calls inside one another: taken from the function's summary, as a
    // call written out is (see `call_function`), rather than handed to code not followed. What
    // it gives is what the summary says it may give back of what there was, or anything.
    if followed.is_none()
      && self.cut == Some(Cut::Limit)
      && let Some(returned) = self.apply_summary(func, args, &extra, &[])
    {
      return Some(Ty::union([returned, Ty::External]));
    }
    followed
  }

  pub(super) fn eval_call(
    &mut self,
    func: FuncId,
    args: Vec<Ty>,
    extra_positional: Vec<Ty>,
    extra_keywords: Vec<(String, Ty)>,
    extra_maybe: Vec<(String, Ty)>,
  ) -> Option<(Ty, Frame)> {
    // Counted, in a statement of a `try` body, where it changed something that was there when
    // the statement began (see `TyCheck::record_try_state`): raising part way, it may have done
    // only some of that.
    let before = self.in_try_statement.then(crate::heap::changes_noted);
    let result = self.eval_body_remembered(func, args, extra_positional, extra_keywords, extra_maybe);
    if before.is_some_and(|before| crate::heap::changes_noted() != before) {
      self.bodies_followed += 1;
    }
    result.map(|(returned, frame)| (self.or_declared(func, returned), frame))
  }

  /// What a call of `func` gives, its body followed to `returned`: where that, or a part of it,
  /// could not be worked out, what the function is declared to return, taken on trust. Not for a
  /// call inside one that is followed: that is done for what it proves, and an annotation proves
  /// nothing.
  fn or_declared(&mut self, func: FuncId, returned: Ty) -> Ty {
    if self.call_depth > 0 || self.def(func).returns.is_none() || !lacks_some(&returned) {
      return returned;
    }
    match self.declared_return(func) {
      Some(declared) => self.filled_in(returned, &declared),
      None => returned,
    }
  }

  /// What the body of `func` is declared to return, where that says enough to go by. `None` for a
  /// generator, which is declared by what calling it gives.
  fn declared_return(&self, func: FuncId) -> Option<Ty> {
    let def = self.def(func);
    let annotation = def.returns.as_ref().filter(|_| !def.is_generator)?;
    let declared = super::usable(self.resolve(self.functions[func].module, annotation))?;
    // Of one with overloads, which of several things it gives is for them to say (PEP 484).
    (!def.is_overloaded || !matches!(declared, Ty::Union(_))).then_some(declared)
  }

  /// `found`, with what is declared of it where it is not known: the whole, one of the things it may
  /// be, or an item of a tuple.
  fn filled_in(&mut self, found: Ty, declared: &Ty) -> Ty {
    match (found, declared) {
      (Ty::External, _) => self.declared_value(declared),
      (Ty::Union(members), _) if members.contains(&Ty::External) => {
        let known = members.iter().filter(|member| **member != Ty::External).cloned();
        let known: Vec<Ty> = known.collect();
        Ty::union(known.into_iter().chain([self.declared_value(declared)]))
      }
      (Ty::Tuple(found), Ty::Tuple(declared)) if found.len() == declared.len() => Ty::Tuple(
        found
          .into_iter()
          .zip(declared)
          .map(|(found, declared)| self.filled_in(found, declared))
          .collect(),
      ),
      (found, _) => found,
    }
  }

  /// What calling `func`, which ran without being followed, gives: what it is declared to return, or
  /// what is not known. `awaited`: where it is a coroutine function, the coroutine is awaited at once.
  pub(super) fn unseen_return(&mut self, func: FuncId, awaited: bool) -> Ty {
    let def = self.def(func);
    let given = !def.is_deferred || (def.is_coroutine && awaited);
    match self.declared_return(func).filter(|_| given && self.call_depth == 0) {
      Some(declared) => self.declared_value(&declared),
      None => Ty::External,
    }
  }

  pub(super) fn eval_body(
    &mut self,
    func: FuncId,
    args: Vec<Ty>,
    mut extra_positional: Vec<Ty>,
    extra_keywords: Vec<(String, Ty)>,
    extra_maybe: Vec<(String, Ty)>,
  ) -> Option<(Ty, Frame)> {
    let class_tests = std::mem::take(&mut self.entry_class_tests);
    if self.recordings > 0 {
      self.reached_log.push(func);
    }
    if self.exhausted {
      self.cut = Some(Cut::Unwinding);
      return None;
    }
    if self.call_depth >= MAX_CALL_DEPTH || self.functions[func].active >= MAX_REENTRY {
      self.cut = Some(Cut::Limit);
      return None;
    }
    // A call of a function that is running, handed what that run was: it would go the same
    // way, and so on without end (`Value(item)` for each item of a value not known). Not
    // followed, as one past the re-entry limit is not.
    let handed: Vec<Ty> = args
      .iter()
      .chain(&extra_positional)
      .chain(extra_keywords.iter().chain(&extra_maybe).map(|(_, ty)| ty))
      .map(|ty| self.load(ty))
      .collect();
    if self.functions[func].active > 0
      && self
        .running
        .iter()
        .any(|(running, given)| *running == func && *given == handed)
    {
      self.cut = Some(Cut::Limit);
      return None;
    }
    let def = self.def(func);
    // What `*args` holds, handed on by `f(*args)`: items of a number not known, if so.
    let given = match (self.varargs_unknown_length, extra_positional.last()) {
      (true, Some(Ty::TupleOf(element))) => Handed {
        positional: Vec::new(),
        keywords: extra_keywords.clone(),
        maybe_keywords: extra_maybe.clone(),
        rest: Some((**element).clone()),
      },
      _ => Handed {
        positional: extra_positional.clone(),
        keywords: extra_keywords.clone(),
        maybe_keywords: extra_maybe.clone(),
        rest: None,
      },
    };
    // `**kwargs` holds both: what it holds under each, when their names are all known.
    let entries = (!extra_maybe.iter().any(|(name, _)| name == ANY_KEYWORD)).then(|| {
      let certain = extra_keywords.iter().map(|keyword| (keyword, true));
      let maybe = extra_maybe.iter().map(|keyword| (keyword, false));
      let mut entries = ty::Entries::default();
      for ((name, value), present) in certain.chain(maybe) {
        let entry = ty::Entry {
          value: value.clone(),
          present,
        };
        entries.insert(ty::Key::Str(name.clone().into()), entry);
      }
      entries
    });
    let mut extra_keywords = extra_keywords;
    extra_keywords.extend(extra_maybe);

    let mut frame = Frame::default();
    let mut args = args.into_iter();
    for param in &def.params {
      // A parameter left to its default, whose value is not followed.
      let ty = args.next().unwrap_or(Ty::External);
      frame.vars.insert(param.name.as_str().into(), ty);
    }
    // A parameter is bound to the argument object itself (6.3.4): what was found of it is.
    for (name, found) in class_tests {
      frame.set_class_tests(&name, found);
    }
    let unknown_length = std::mem::take(&mut self.varargs_unknown_length);
    if let Some(name) = &def.vararg {
      let varargs = match extra_positional.pop() {
        Some(of_unknown_length) if unknown_length => of_unknown_length,
        last => Ty::Tuple(extra_positional.into_iter().chain(last).collect()),
      };
      frame.vars.insert(name.as_str().into(), varargs);
    }
    if let Some(name) = &def.kwarg {
      // Keyed by the names the keywords were given under.
      let (key, value) = if extra_keywords.is_empty() {
        (Ty::Never, Ty::Never)
      } else {
        (
          match extra_keywords.iter().any(|(name, _)| name == ANY_KEYWORD) {
            true => Ty::Str(None),
            false => Ty::named_keys(extra_keywords.iter().map(|(name, _)| name.clone())),
          },
          Ty::union(extra_keywords.into_iter().map(|(_, ty)| ty)),
        )
      };
      let kwargs = self.alloc(Ty::Dict {
        key: Box::new(key),
        value: Box::new(value),
        entries: entries
          .filter(|entries| entries.len() <= ty::MAX_ENTRIES)
          .map(crate::ty::Shared::new),
        known: None,
      });
      frame.vars.insert(name.as_str().into(), kwargs);
    }

    // The body runs in the module it was defined in, and its expressions are that module's.
    let info = &self.functions[func];
    let module = info.module;
    let entered = self
      .scope
      .enter_call(module, info.home, info.home_is_module);
    if !entered {
      return None;
    }
    let caller = (self.module, self.current);
    self.module = &self.modules[module];
    self.current = module;
    self.functions[func].active += 1;
    self.call_depth += 1;
    self.running.push((func, handed));
    let ctx = FnCtx {
      func: Some(func),
      given: Some(given),
      ..FnCtx::default()
    };
    // A call made from code that is not itself being evaluated for a call gets a budget of
    // its own (within its enclosing one); calls inside it share that.
    let ((ctx, frame), gave_up) = if self.call_depth == 1 {
      let budget = match (self.making_class.is_empty(), self.running_test) {
        (false, _) => METACLASS_BUDGET,
        (true, true) if self.setting_up => SETUP_BUDGET,
        (true, true) => TEST_BUDGET,
        (true, false) if self.as_declared => DECLARED_CALL_BUDGET,
        (true, false) => CALL_BUDGET,
      };
      self.with_budget(budget, true, |this| this.infer_body(def, ctx, frame))
    } else {
      // Setting up a call and joining its paths back is work that no statement accounts
      // for: a short function that calls itself from a comprehension would otherwise fan out
      // almost for free.
      match self.fuel.checked_sub(NESTED_CALL_COST) {
        Some(left) => self.fuel = left,
        None => self.exhausted = true,
      }
      let result = self.infer_body(def, ctx, frame);
      (result, self.exhausted)
    };
    self.running.pop();
    self.call_depth -= 1;
    self.functions[func].active -= 1;
    (self.module, self.current) = caller;
    self.scope.exit_call();

    self.yielded = None;
    self.last_call_returned = gave_up || ctx.saw_unsupported || ctx.ret.is_some();
    if gave_up {
      self.cut = Some(Cut::RanOut);
      return None;
    }
    if !ctx.saw_unsupported {
      self.yielded = ctx.yields.clone();
    }
    // Followed to the end of every path, and none returns: the call never does.
    if !self.last_call_returned {
      return Some((Ty::Never, frame));
    }
    Some((ctx.return_ty(), frame))
  }

  /// Whether `super(class, receiver).attr` finds `object`'s: no class after `class` in the
  /// order of the receiver's class defines `attr`, and none of them is from outside the project.
  pub(super) fn super_reaches_object(&self, class: usize, receiver: &Ty, attr: &str) -> bool {
    let Some(actual) = self.class_of(receiver) else {
      return false;
    };
    let mro = &self.classes[actual].mro;
    let Some(at) = mro.iter().position(|each| *each == class) else {
      return false;
    };
    mro[at + 1..]
      .iter()
      .all(|after| !self.classes[*after].outside && !self.classes[*after].attrs.contains_key(attr))
      && !self.is_opaque(actual)
  }

  /// `getattr(object, "attr")`: read as `object.attr` would be. A property's getter runs, and
  /// so may `__get__` and `__getattr__`. Not an error if it is missing: `getattr` is how code
  /// asks for a name it is not sure of.
  pub(super) fn read_named(&mut self, object: ExprId, object_ty: &Ty, attr: &str) -> Ty {
    self.read_named_at(object, object_ty, attr, None)
  }

  /// [`TyCheck::read_named`], an attribute the object certainly lacks reported at `at` as the
  /// read written out would be.
  pub(super) fn read_named_at(&mut self, object: ExprId, object_ty: &Ty, attr: &str, at: Option<TextRange>) -> Ty {
    // A module of the project that may answer with its `__getattr__` is asked, as a read is.
    if let Ty::Module(module) = object_ty
      && let Some(target) = self.index.module(module)
    {
      self.ask_module_getattr(target, attr);
    }
    // What `getattr(obj, "__dict__")` gives changes the object, as `obj.__dict__` does.
    if matches!(attr, "__dict__" | "__setattr__") && object_ty.instance_class().is_some() {
      self.note_given_unseen_names(object_ty);
      self.escape_expr(object, object_ty);
    }
    // A method of a list, set or dict, to be called unseen.
    if matches!(
      self.load(object_ty),
      Ty::List(_, _) | Ty::Set(_) | Ty::Dict { .. }
    ) {
      self.escape_expr(object, object_ty);
    }
    if let Some(getter) = self.property_getter(object_ty, attr) {
      return self.read_property(object_ty, attr, &getter);
    }
    if let Some(getter) = self.cached_getter(object_ty, attr) {
      return self.read_cached(object_ty, attr, &getter);
    }
    if let Some(answered) = self.follow_read_hook(object_ty, attr, None) {
      return answered;
    }
    if let Some(answered) = self.read_from_each(object, object_ty, attr) {
      return answered;
    }
    self.run_read_hooks(object_ty, attr);
    match at {
      Some(at) => self.attribute_ty(object_ty, attr, at),
      None => self.lookup_attribute(object_ty, attr).unwrap_or(Ty::External),
    }
  }

  /// A call whose arguments are not known (see [`hir::Expr::UnpackingCall`]): what is called
  /// runs with them, unseen. What is handed to it may be changed or kept, and what it gives
  /// back is not known. The rest of the function is followed as before.
  pub(super) fn infer_unpacking_call(
    &mut self,
    callee: ExprId,
    values: &[ExprId],
    written: Option<(ExprId, &'m hir::Spread)>,
  ) -> Ty {
    let module = self.module;
    let relied = self.relied_on_declared.get();
    let (callee_ty, receiver) = match &module.exprs[callee] {
      Expr::Attribute { object, attr } => {
        let object_ty = self.infer_expr(*object);
        let ty = self.infer_attribute(callee, *object, &object_ty, attr);
        // A value set on the object itself is not handed the object, as a method is.
        let own_value = matches!(
          self.load(&object_ty),
          Ty::Instance { attrs, .. } if attrs.contains_key(attr)
        );
        (ty, (!own_value).then_some((*object, object_ty)))
      }
      _ => (self.infer_expr(callee), None),
    };
    // What is written out fails all the same, whatever is handed on.
    if let Some((call, spread)) = written {
      let callee_relied = self.relied_on_declared.get();
      self.check_written_out(&callee_ty, callee_relied, call, spread);
      self.queue_written_out(call, callee, spread);
      self.relied_on_declared.set(relied || callee_relied);
    }
    let handed: Vec<Ty> = values.iter().map(|value| self.infer_expr(*value)).collect();
    self.call_unknown(&callee_ty, receiver, &handed)
  }

  /// [`Self::infer_unpacking_call`] once what is called and what it is handed are known.
  fn call_unknown(
    &mut self,
    callee_ty: &Ty,
    receiver: Option<(ExprId, Ty)>,
    handed: &[Ty],
  ) -> Ty {
    // What is called, and what it was read from, as shown: what `--why` says of it.
    let said = crate::heap::explaining().then(|| {
      let callee = self.show(callee_ty).to_string();
      match &receiver {
        Some((_, object)) => format!(
          "handed to what is called here, `{callee}`, read from `{}`, which is not followed",
          self.show(object)
        ),
        None => format!("handed to what is called here, `{callee}`, which is not followed"),
      }
    });
    crate::heap::giving_up_because(
      || said.unwrap_or_default(),
      || self.call_unknown_now(callee_ty, receiver, handed),
    )
  }

  /// [`TyCheck::call_unknown`], for the reason already given.
  fn call_unknown_now(
    &mut self,
    callee_ty: &Ty,
    receiver: Option<(ExprId, Ty)>,
    handed: &[Ty],
  ) -> Ty {
    self.may_raise_anything();
    for ty in handed {
      self.escape(ty);
    }
    self.run_called_unseen(callee_ty, receiver.as_ref());
    Ty::External
  }

  /// What `callee` runs when it is called with arguments not known: not what it is handed. One
  /// of several is called whichever it is.
  fn run_called_unseen(&mut self, callee: &Ty, receiver: Option<&(ExprId, Ty)>) {
    match callee {
      Ty::Union(members) => {
        for member in members {
          self.run_called_unseen(member, receiver);
        }
      }
      Ty::Function { id, .. } => self.run_unseen(*id),
      Ty::BoundMethod { receiver, function } => {
        if let Ty::Function { id, .. } = **function {
          self.run_unseen(id);
        }
        self.escape(receiver);
      }
      // Making an object runs its constructor, and the code that made it may go on to call
      // anything the object has.
      Ty::Class { id, .. } => {
        self.run_methods_unseen(*id);
      }
      other => {
        self.escape(other);
        if let Some((object, object_ty)) = receiver {
          self.escape_expr(*object, object_ty);
        }
      }
    }
  }

  /// What a call that unpacks something does where it is not followed with what it unpacks:
  /// the call made with arguments not known. `evaluated` is what is called and the object it
  /// is read from, if they have been evaluated already.
  fn fall_back(
    &mut self,
    fallback: Fallback<'m>,
    callee: ExprId,
    evaluated: Option<(Ty, Option<(ExprId, Ty)>)>,
  ) -> Ty {
    match (fallback, evaluated) {
      (Fallback::Expr(expr), _) => self.infer_expr(expr),
      (Fallback::Values(values), None) => self.infer_unpacking_call(callee, values, None),
      (Fallback::Values(values), Some((callee_ty, receiver))) => {
        let handed: Vec<Ty> = values.iter().map(|value| self.infer_expr(*value)).collect();
        self.call_unknown(&callee_ty, receiver, &handed)
      }
    }
  }

  /// A call of a function of the project that unpacks something not known (`f(*args, key=1)`),
  /// checked for what fails however many items that passes and whatever keys (6.3.4): a
  /// keyword written out that names no parameter, where the function takes no `**kwargs`, and
  /// more positional arguments written out than it takes, where it takes no `*args`.
  fn check_written_out(&mut self, callee_ty: &Ty, callee_relied: bool, call: ExprId, spread: &hir::Spread) {
    // Whether it fits rests on an annotation only if finding the function did.
    let (callee_ty, declared) = callee_ty.undeclared();
    let relied = self.relied_on_declared.replace(callee_relied || declared);
    self.check_written_out_to(callee_ty, call, spread);
    self.relied_on_declared.set(relied || self.relied_on_declared.get());
  }

  fn check_written_out_to(&mut self, callee_ty: &Ty, call: ExprId, spread: &hir::Spread) {
    let (func, skip) = match callee_ty {
      Ty::Function { id, .. } => (*id, 0),
      Ty::BoundMethod { function, .. } => match &**function {
        Ty::Function { id, .. } => (*id, 1),
        _ => return,
      },
      _ => return,
    };
    if let Some(problem) = self.written_out_problem(func, skip, call, spread) {
      self.report_written_out(func, problem);
    }
  }

  /// `self.method(*args, ...)` or `super().method(*args, ...)` in a method: checked as the
  /// class defines the method once it is complete (see [`TyCheck::check_self_calls`]), for
  /// what is written out.
  fn queue_written_out(&mut self, call: ExprId, callee: ExprId, spread: &'m hir::Spread) {
    let module = self.module;
    let (called, above) = match self.named_in_super(callee) {
      Some(named) => (Some(named), true),
      None => match &module.exprs[callee] {
        Expr::Attribute { object, attr } if !super::is_dunder(attr) => match &module.exprs[*object] {
          Expr::Name(name) => (Some((name, attr.as_str())), false),
          _ => (None, false),
        },
        _ => (None, false),
      },
    };
    if let Some((name, attr)) = called
      && self.call_depth == 0
      && self.quiet == 0
      && let Some((method, class)) = self.method_of_self(name)
    {
      self.self_calls.push(SelfCall {
        above,
        class,
        method,
        module: self.current,
        call,
        attr: attr.to_string(),
        args: &spread.args,
        arg_tys: Vec::new(),
        keywords: &spread.keywords,
        keyword_tys: Vec::new(),
        spread: Some(spread),
      });
    }
  }

  /// What fails in calling `func` (after its first `skip` parameters, a bound `self`) as
  /// `call` is written, whatever its unpacking passes (see [`Self::check_written_out`]): the
  /// rule, what is said, and where.
  fn written_out_problem(
    &self,
    func: FuncId,
    skip: usize,
    call: ExprId,
    spread: &hir::Spread,
  ) -> Option<(Rule, String, ExprId)> {
    let def = self.def(func);
    // Decorated, it may be something else; a declaration's body is not what runs.
    if def.is_decorated || def.is_declaration {
      return None;
    }
    let callee_name = &def.name;
    let params = def.params.get(skip..).unwrap_or_default();
    let unplaced = skip.saturating_sub(def.params.len());
    let positional = params
      .iter()
      .filter(|param| param.kind != ParamKind::KeywordOnly)
      .count();
    let written = spread.args.len() + spread.rest.iter().filter(|(_, starred)| !starred).count() + unplaced;
    if written > positional && !def.has_varargs {
      let required = params
        .iter()
        .filter(|param| param.kind != ParamKind::KeywordOnly && !param.has_default)
        .count();
      let expected = if required == positional {
        format!("{required}")
      } else {
        format!("{required} to {positional}")
      };
      return Some((
        Rule::Arity,
        format!("`{callee_name}` takes {expected} positional argument(s) but at least {written} were given"),
        call,
      ));
    }
    if def.has_kwargs {
      return None;
    }
    spread.keywords.iter().find_map(|(name, keyword)| {
      let named = params
        .iter()
        .any(|param| param.name == *name && param.kind != ParamKind::PositionalOnly);
      (!named).then(|| {
        (
          Rule::KeywordArgument,
          format!("`{callee_name}` got an unexpected keyword argument `{name}`"),
          *keyword,
        )
      })
    })
  }

  fn report_written_out(&mut self, func: FuncId, (rule, message, at): (Rule, String, ExprId)) {
    let def = self.def(func);
    let span = self.module.span(at);
    self.report(Diagnostic::new(rule, message, span).with_label_in(self.file_of(func), def.name_span, "defined here"));
  }

  /// The arguments of a call that unpacks values (see [`hir::Expr::UnpackingCall`]),
  /// evaluated in order: those written before the first `*`, the keyword arguments written
  /// with a name, and the rest as handed on, a tuple or list of known items unpacked into
  /// them and a dict of known keys into keywords, certain or not. Every value evaluated, if
  /// something unpacked is not known.
  #[allow(clippy::type_complexity)]
  fn spread_arguments(
    &mut self,
    spread: &hir::Spread,
  ) -> Result<(Vec<Ty>, Vec<Ty>, Handed), Vec<Ty>> {
    let mut evaluated = Vec::new();
    let mut known = true;
    let arg_tys: Vec<Ty> = spread.args.iter().map(|arg| self.infer_expr(*arg)).collect();
    evaluated.extend(arg_tys.iter().cloned());
    let mut handed = Handed::default();
    for (value, starred) in &spread.rest {
      // What `*` unpacks is gone through as the arguments are evaluated (6.3.4): a generator
      // expression written there, at once.
      if *starred {
        self.consumed_now = Some(*value);
        self.runs_through(*value);
      }
      let ty = self.infer_expr(*value);
      // After items of a number not known, where each goes is not known.
      if handed.rest.is_some() {
        known = false;
      } else if !*starred {
        handed.positional.push(ty.clone());
      } else if let Some((items, rest)) = self.unpacked(&ty) {
        handed.positional.extend(items);
        handed.rest = rest;
      } else {
        known = false;
      }
      evaluated.push(ty);
    }
    let mut keyword_tys = Vec::new();
    let mut mappings = spread.mappings.iter().peekable();
    for index in 0..=spread.keywords.len() {
      while let Some((_, value)) = mappings.next_if(|(before, _)| *before == index) {
        let ty = self.infer_expr(*value);
        match self.keys_unpacked(&ty) {
          Some((certain, maybe)) => {
            handed.keywords.extend(certain);
            handed.maybe_keywords.extend(maybe);
          }
          None => known = false,
        }
        evaluated.push(ty);
      }
      if let Some((_, keyword)) = spread.keywords.get(index) {
        let ty = self.infer_expr(*keyword);
        keyword_tys.push(ty.clone());
        evaluated.push(ty);
      }
    }
    if known {
      Ok((arg_tys, keyword_tys, handed))
    } else {
      Err(evaluated)
    }
  }

  /// What `wrapped.attr()` gives, `attr` one of the methods of the cache of a function that
  /// `lru_cache` wraps, read through the function or a method bound to it, with nothing of
  /// that name set on it: `None` for `cache_clear`, the declared `CacheInfo` for
  /// `cache_info`, a dict for `cache_parameters`. `None` for anything else.
  fn cache_method(&mut self, wrapped: ExprId, attr: &str) -> Option<Ty> {
    let ty = self.read_only(wrapped);
    let function = match self.load(&ty) {
      Ty::BoundMethod { function, .. } => *function,
      function => function,
    };
    let Ty::Function { id, .. } = function else {
      return None;
    };
    if !self.functions[id].cached
      || self.function_dict_has(&function, attr) != Some(Some(false))
    {
      return None;
    }
    Some(match attr {
      "cache_clear" => Ty::None,
      "cache_info" => match self.stdlib.class_named("functools", "_CacheInfo") {
        Some(item) => match self.stdlib.value(item) {
          Ty::Stub(stub) => Ty::StubInstance(stub, Vec::new()),
          _ => Ty::External,
        },
        None => Ty::External,
      },
      _ => Ty::External,
    })
  }

  /// `super(C, self).__get__(instance[, owner])` where `self` is an object of a class built on
  /// `classmethod` or `staticmethod` and no class after `C` in its order defines `__get__`:
  /// the builtin's `__get__` (Library Reference, `classmethod`), binding the function `self`
  /// holds to `owner`, or, where that is `None` or not given, to the class of `instance`.
  fn super_builtin_get(&mut self, sup: ExprId, args: &[ExprId]) -> Option<Ty> {
    let Ty::Super { class: named, receiver } = self.infer_expr(sup) else {
      return None;
    };
    let kind = match self.load(&receiver) {
      Ty::Instance { class, .. } => class,
      _ => return None,
    };
    self.classes[kind].wraps_function?;
    let order = &self.classes[kind].mro;
    let after = order.iter().position(|member| *member == named)?;
    if order[after + 1..]
      .iter()
      .any(|member| self.classes[*member].attrs.contains_key("__get__"))
    {
      return None;
    }
    let tys: Vec<Ty> = args.iter().map(|arg| self.infer_expr(*arg)).collect();
    let owner = match tys.as_slice() {
      [_, owner] if !matches!(owner, Ty::None) => owner.clone(),
      [instance, ..] if !matches!(instance, Ty::None) => match self.class_of(instance) {
        Some(class) => Ty::Class {
          id: class,
          name: self.class_name(class).into(),
        },
        None => return Some(Ty::External),
      },
      _ => return Some(Ty::External),
    };
    self.builtin_method_get(&receiver, kind, &owner)
  }

  /// `owner.__new__(made)` that is `object.__new__` (data model 3.3.1): `owner` is `object`
  /// itself, a class of the project that `made` is built from and none of whose order has a
  /// `__new__`, or `super(...)` whose classes after the one named have none. It makes an
  /// object of `made`, a class of the project with no metaclass, without running anything
  /// else, whatever `__new__` `made` has itself. How an object is copied (peewee's `clone`),
  /// with its `__dict__` then filled in, and what a `__new__` of the project starts from.
  fn object_new(&mut self, owner: ExprId, made: ExprId) -> Option<Ty> {
    let is_object = self.names_builtin(owner, "object");
    let owner_ty = self.infer_expr(owner);
    let Ty::Class { id: class, name } = self.infer_expr(made) else {
      return None;
    };
    let info = &self.classes[class];
    let from_object = match &owner_ty {
      _ if is_object => true,
      Ty::Class { id: owner, .. } => {
        info.mro.contains(owner) && self.class_attribute(*owner, "__new__").is_none()
      }
      Ty::Super { class: named, receiver } if matches!(&**receiver, Ty::Class { id, .. } if *id == class) => {
        self.super_class_order(*named, receiver).is_some_and(|after| {
          after
            .iter()
            .all(|member| !self.classes[*member].attrs.contains_key("__new__"))
        })
      }
      _ => false,
    };
    let plain = from_object
      && !info.holds_dict
      && info.mro.iter().all(|member| {
        let member = &self.classes[*member];
        !member.outside
          && member.metaclass.is_none()
          && !member.made_by_metaclass
          && !member.reads_hooked
          && !member.replaced
      });
    plain.then(|| {
      self.alloc(Ty::Instance {
        class,
        name,
        attrs: IndexMap::default().into(),
        partial: false,
      })
    })
  }

  /// Gives `instance`, a new object of a class that inherits from `dict`, the dict it holds
  /// (see [`crate::infer::ClassInfo::holds_dict`]). With no `__init__` of the project's, it is
  /// `dict`'s, which fills it as `dict(...)` would from what the call passes: nothing, or one
  /// dict, and keywords. Otherwise, or passed anything else, what it holds is not known: an
  /// `__init__` of the project's may fill it through `dict.__init__`, which is not followed.
  fn give_held_dict(&mut self, instance: &Ty, dicts_init: bool, call: &CallArgs<'_>) {
    let Ty::Ref(object) = instance else {
      return;
    };
    let unknown = || Ty::dict(Ty::External, Ty::External);
    let mut held = if !dicts_init || !call.handed.is_empty() {
      unknown()
    } else {
      match call.arg_tys.as_slice() {
        [] => Ty::dict_of(ty::Entries::default()),
        [given] => match self.load(given) {
          dict @ Ty::Dict { .. } => dict,
          _ => unknown(),
        },
        _ => unknown(),
      }
    };
    for ((name, _), value) in call.keywords.iter().zip(&call.keyword_tys) {
      let key = Ty::Str(Some(name.clone().into()));
      held = match held {
        Ty::Dict {
          key: keys,
          value: values,
          entries,
          known,
        } => {
          let (entries, known) =
            super::collections::put_in(entries.as_deref(), known.as_deref(), &key, value, &|key: &Ty| {
              self.dict_key(key)
            });
          match entries {
            Some(entries) => Ty::dict_of(entries.into_inner()),
            None => Ty::Dict {
              key: Box::new(Ty::union([*keys, key])),
              value: Box::new(Ty::union([*values, value.clone()])),
              entries: None,
              known,
            },
          }
        }
        other => other,
      };
    }
    if !matches!(held.entries(), Some(_)) {
      // Whatever it was handed may be in it, held where it is not followed.
      for value in call.arg_tys.iter().chain(&call.keyword_tys) {
        self.escape(value);
      }
    }
    let held = self.alloc(held);
    if let Ty::Instance {
      class,
      name,
      mut attrs,
      partial,
    } = self.scope.heap.contents(*object)
    {
      attrs.insert(crate::infer::HELD_DICT.to_string(), held);
      self.scope.heap.store(
        *object,
        Ty::Instance {
          class,
          name,
          attrs,
          partial,
        },
      );
    }
  }

  /// The `__new__` calling class `class` runs, where it is a function of the project that is
  /// followed: the class and every class it is built from are the project's, with no
  /// metaclass, nothing answering reads itself, and no dict held.
  pub(super) fn followed_new(&self, class: ClassId) -> Option<Ty> {
    let info = &self.classes[class];
    let plain = !info.holds_dict
      && info.mro.iter().all(|member| {
        let member = &self.classes[*member];
        !member.outside
          && member.metaclass.is_none()
          && !member.made_by_metaclass
          && !member.reads_hooked
          && !member.replaced
      });
    if !plain {
      return None;
    }
    match self.class_attribute(class, "__new__")? {
      function @ Ty::Function { .. } => Some(function.clone()),
      Ty::Descriptor(DescriptorKind::Static, function) => match &**function {
        function @ Ty::Function { .. } => Some(function.clone()),
        _ => None,
      },
      _ => None,
    }
  }

  /// `Class(args)` where the class's own `__new__` is followed (data model 3.3.1): it is
  /// called with the class first, and what it gives, if an object of the class, then has its
  /// `__init__` run with the same arguments; anything else is given as it is.
  fn instantiate_through_new(
    &mut self,
    class: ClassId,
    name: &str,
    new: Ty,
    call: &CallArgs<'_>,
  ) -> Ty {
    let Ty::Function {
      id: new, params, ..
    } = new
    else {
      return Ty::External;
    };
    let cls = Ty::Class {
      id: class,
      name: name.into(),
    };
    let made = match self.call_function(name, new, &params, Some(cls), call) {
      Ok((made, _)) => made,
      Err(skipped) => {
        if skipped.unfollowed() {
          self.unevaluated(new, skipped);
        }
        self.summarized = None;
        self.escape_args(call);
        if let Some(Ty::Function { id, .. }) = self.class_attribute(class, "__init__") {
          let id = *id;
          self.run_unseen(id);
        }
        return Ty::External;
      }
    };
    match self.load(&made) {
      Ty::Instance {
        class: made_class,
        name: made_name,
        ..
      } if self.classes[made_class].mro.contains(&class) => {
        self.init_object(made_class, made_name.to_string(), made, call)
      }
      // An object of a class of the project not built from this one, or a builtin value:
      // `__init__` does not run.
      Ty::Instance { class: other, .. } if !self.classes[other].outside => made,
      Ty::None
      | Ty::Bool(_)
      | Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. } => made,
      _ => {
        self.escape_args(call);
        if let Some(Ty::Function { id, .. }) = self.class_attribute(class, "__init__") {
          let id = *id;
          self.run_unseen(id);
        }
        Ty::External
      }
    }
  }

  /// `Class(args)`: runs `__init__` on a fresh instance to learn its attributes.
  fn instantiate(&mut self, class: ClassId, name: String, call: &CallArgs<'_>) -> Ty {
    if let Some(new) = self.followed_new(class) {
      return self.instantiate_through_new(class, &name, new, call);
    }
    let instance = self.alloc(Ty::Instance {
      class,
      name: name.clone().into(),
      attrs: IndexMap::default().into(),
      partial: false,
    });
    let init = self.class_attribute(class, "__init__").cloned();
    if self.classes[class].holds_dict {
      self.give_held_dict(&instance, init.is_none(), call);
    }
    // `__new__`, a metaclass, or an `__init__` that is not a plain function: what calling the
    // class gives is not known, and whatever runs gets the arguments.
    if self.classes[class].construction_unknown || init.as_ref().is_some_and(Ty::says_nothing) {
      self.escape_args(call);
      // Its own `__new__` and `__init__` run all the same, as far as they are the project's.
      for hook in ["__new__", "__init__"] {
        if let Some(Ty::Function { id, .. }) = self.class_attribute(class, hook) {
          let id = *id;
          self.run_unseen(id);
        }
      }
      return Ty::External;
    }
    self.init_object(class, name, instance, call)
  }

  /// Runs the `__init__` of `class` on `instance`, an object of it just made, with the
  /// arguments of `call`: the object as `__init__` leaves it.
  fn init_object(&mut self, class: ClassId, name: String, instance: Ty, call: &CallArgs<'_>) -> Ty {
    let init = self.class_attribute(class, "__init__").cloned();
    if init.as_ref().is_some_and(Ty::says_nothing) {
      self.escape_args(call);
      // Its own `__new__` and `__init__` run all the same, as far as they are the project's.
      for hook in ["__new__", "__init__"] {
        if let Some(Ty::Function { id, .. }) = self.class_attribute(class, hook) {
          let id = *id;
          self.run_unseen(id);
        }
      }
      return Ty::External;
    }
    let Some(Ty::Function { id, params, .. }) = init else {
      // An `__init__` of a library's runs unseen, and may raise anything.
      if init.is_some() || self.is_opaque(class) {
        self.may_raise_anything();
      }
      // `classmethod(f)` or `staticmethod(f)`, built on: the object holds `f`.
      if self.classes[class].wraps_function.is_some()
        && init.is_none()
        && let [function] = call.arg_tys.as_slice()
        && call.keywords.is_empty()
        && call.handed.is_empty()
        && let Ty::Ref(object) = &instance
        && let Ty::Instance {
          class,
          name,
          mut attrs,
          partial,
        } = self.scope.heap.contents(*object)
      {
        attrs.insert(crate::infer::HELD_FUNCTION.to_string(), function.clone());
        self.scope.heap.store(
          *object,
          Ty::Instance {
            class,
            name,
            attrs,
            partial,
          },
        );
        return instance;
      }
      let has_args = !call.is_empty();
      // An inherited `__init__` we cannot see may take anything. `object.__init__` takes
      // the arguments `__new__` was given where the class has a `__new__` of its own.
      if init.is_none()
        && has_args
        && !self.is_opaque(class)
        && self.class_attribute(class, "__new__").is_none()
      {
        self.error(
          Rule::Arity,
          format!("`{name}` takes no arguments"),
          self.module.span(call.call),
        );
      }
      return instance;
    };

    let self_param = self.def(id).params.first().map(|p| p.name.clone());
    let result = self.call_function(&name, id, &params, Some(instance.clone()), call);
    match (result, self_param) {
      // It raised: there is no object.
      (Ok((Ty::Never, _)), _) => Ty::Never,
      (Ok((_, mut frame)), Some(self_param)) => match frame.vars.swap_remove(self_param.as_str()) {
        // The object as `__init__` left it.
        Some(after) if after == instance => after,
        // `__init__` rebound its first parameter, or the object escaped: not known.
        _ => Ty::External,
      },
      // `__init__` was not followed (too deep, too much work, no `self` to follow it by), so
      // what it set on the object is not known.
      (Err(skipped), _) => {
        if skipped.unfollowed() {
          self.unevaluated(id, skipped);
          self.escape_args(call);
        }
        // What it returns is the object made, which is not known.
        self.summarized = None;
        if matches!(skipped, Skipped::Rejected | Skipped::Unwinding)
          || self.classes[class].construction_unknown
        {
          return Ty::External;
        }
        // A constructor that is only declared makes what the class is declared to be.
        if skipped == Skipped::Declared {
          let made = Ty::Instance {
            class,
            name: name.clone().into(),
            attrs: IndexMap::default().into(),
            partial: true,
          };
          return self.declared_value(&made);
        }
        // Whatever `__init__` does, calling the class gives the object it was handed (3.3.1),
        // which it may have kept elsewhere too; what that holds is not known.
        self.escape(&instance);
        instance
      }
      (Ok(_), None) => Ty::External,
    }
  }
}

impl TyCheck<'_> {
  /// The arguments of `call`, a call of the standard library function `stub`, all by position:
  /// a keyword argument binds to the parameter of that name (language reference 6.3.4), put
  /// where that parameter is. Only where every signature the stub gives has the parameters
  /// so named in the same places, and the arguments then fill them from the first with no gap;
  /// `None` otherwise.
  fn by_position(&self, stub: &crate::ty::StubRef, call: &CallArgs<'_>) -> Option<Vec<Ty>> {
    if call.keywords.is_empty() {
      return Some(call.arg_tys.clone());
    }
    let item = self.stdlib.get(stub.id);
    let StubItem::Function {
      signatures,
      skips_first,
      ..
    } = &*item
    else {
      return None;
    };
    let mut places: Option<Vec<usize>> = None;
    for signature in signatures {
      let params: Vec<&hir::Param> = signature
        .params
        .iter()
        .skip(usize::from(*skips_first))
        .collect();
      let here: Option<Vec<usize>> = call
        .keywords
        .iter()
        .map(|(name, _)| {
          params
            .iter()
            .position(|param| &param.name == name && param.kind == hir::ParamKind::Regular)
        })
        .collect();
      let here = here?;
      match &places {
        Some(places) if *places != here => return None,
        _ => places = Some(here),
      }
    }
    let places = places?;
    let mut positional: Vec<Option<Ty>> = call.arg_tys.iter().cloned().map(Some).collect();
    for (place, ty) in places.into_iter().zip(&call.keyword_tys) {
      if positional.len() <= place {
        positional.resize(place + 1, None);
      }
      if positional[place].is_some() {
        return None;
      }
      positional[place] = Some(ty.clone());
    }
    // A parameter before one given by keyword, itself not given: `Absent`, which only the
    // declarations that take that are given (see `library::Known::gaps`).
    Some(
      positional
        .into_iter()
        .map(|given| given.unwrap_or(Ty::Absent))
        .collect(),
    )
  }

  /// A call of a function or class of the standard library, checked against what its stub
  /// says it takes: each of its signatures, overloads and versions. What a stub says is not
  /// proven, so what is found is a warning, and only when no signature takes the call.
  /// Calls what `functools.partial` made of `made_with` (see [`make_partial`]): `func` called
  /// with the arguments it was made with by position, then those given here, and with the
  /// keywords it was made with, each but those given here again, which replace them.
  fn call_partial(&mut self, callee: ExprId, made_with: Ty, pure: bool, call: &CallArgs<'_>) -> Ty {
    let (function, stored, stored_keywords) = partial_parts(made_with);
    let given: Vec<&str> = call
      .keywords
      .iter()
      .map(|(name, _)| name.as_str())
      .chain(call.handed.keywords.iter().map(|(name, _)| name.as_str()))
      .collect();
    let mut handed = Handed {
      positional: Vec::new(),
      keywords: call.handed.keywords.clone(),
      maybe_keywords: call.handed.maybe_keywords.clone(),
      rest: call.handed.rest.clone(),
    };
    for (name, value) in stored_keywords {
      if given.contains(&name.as_str()) {
        continue;
      }
      // A dict unpacked with `**` may pass it again, replacing it.
      let mut value = value;
      if let Some(at) = handed.maybe_keywords.iter().position(|(maybe, _)| *maybe == name) {
        let (_, again) = handed.maybe_keywords.remove(at);
        value = value.join(&again);
      }
      if let Some((_, again)) = handed.maybe_keywords.iter().find(|(maybe, _)| maybe == ANY_KEYWORD) {
        value = value.join(again);
      }
      handed.keywords.push((name, value));
    }
    let (args, arg_tys): (&[ExprId], Vec<Ty>) = if stored.is_empty() {
      handed.positional = call.handed.positional.clone();
      (call.args, call.arg_tys.clone())
    } else {
      // What it was made with comes first: what is written here is handed after it.
      handed.positional = stored
        .into_iter()
        .chain(call.arg_tys.iter().cloned())
        .chain(call.handed.positional.iter().cloned())
        .collect();
      (&[], Vec::new())
    };
    let inner = CallArgs {
      call: call.call,
      args,
      arg_tys,
      keywords: call.keywords,
      keyword_tys: call.keyword_tys.clone(),
      handed,
    };
    self.dispatch_call(callee, function, &None, pure, &inner)
  }

  /// What function `id` was inferred to give a call that was not followed: `ret`, what calling
  /// it gives, or where a coroutine function was awaited, what its body returns.
  fn inferred_result(&self, id: FuncId, ret: &Ty) -> Ty {
    match self.def(id).is_coroutine && self.awaited_followed {
      true => self.functions[id].awaited_ret.clone().unwrap_or(Ty::External),
      false => ret.clone(),
    }
  }

  /// What calling `function`, the coroutine function `id` or a method of it bound to its object,
  /// gives: a coroutine (3.4.2), which holds the function and the arguments. None of its body has
  /// run, and none will unless it is awaited, or handed to code that may await it.
  ///
  /// It also holds a list of its own in the store, which is empty until the coroutine is awaited
  /// or closed: it can be run once.
  fn make_coroutine(&mut self, id: FuncId, function: Ty, call: &CallArgs<'_>) -> Ty {
    self.coroutine_made = Some((self.current, call.call, self.def(id).name.clone()));
    let made = self.stub_object("types", "CoroutineType");
    let args = call.arg_tys.iter().chain(&call.handed.positional).cloned();
    if let Ty::StubInstance(stub, _) = &made
      && let Some(held) = held_call(function.clone(), args.collect(), call)
    {
      let used = self.alloc(Ty::List(Box::new(Ty::Never), Some(Vec::new().into())));
      return Ty::Made(stub.clone(), Box::new(Ty::Tuple(vec![held, used])));
    }
    // What it is given is not all known: it may run at any time from now on.
    crate::heap::giving_up_for("handed to a coroutine not followed", || {
      self.release_function(id);
      self.escape_args(call);
      self.escape(&function);
    });
    made
  }

  /// What `await value` gives, `value` written at `expr` and not a call of a coroutine function
  /// there (which [`TyCheck::call_function`] runs at once). What fails as the body runs is
  /// reported there, as for a call; or by the call it is part of (`in_call`: `asyncio.run(value)`).
  pub(super) fn await_value(&mut self, expr: ExprId, value: Ty, in_call: bool) -> Ty {
    let members = match &value {
      Ty::Union(members) => &members[..],
      value => std::slice::from_ref(value),
    };
    // Values of builtin types, functions and classes have no `__await__`, nor do objects of a
    // class of the project's all of which is seen and does not define one (6.4).
    if members.iter().all(|member| self.is_awaitable(member) == Some(false)) {
      let message = format!("`{}` cannot be awaited", self.show(&value));
      self.error(Rule::NotAwaitable, message, self.module.span(expr));
      return Ty::Error;
    }
    // Each thing it may be that can be awaited is a coroutine whose call is held, or not known.
    let held = |member: &Ty| member.is_coroutine() && matches!(member, Ty::Made(..));
    let followed = members.iter().any(held)
      && members
        .iter()
        .all(|member| held(member) || matches!(member, Ty::None | Ty::External));
    if !followed {
      self.may_raise_anything();
      // What its function is declared to return, where that is all there is to go by.
      if let Ty::StubInstance(_, arguments) = value.undeclared().0
        && value.is_coroutine()
        && let Some(returned) = arguments.get(2).filter(|returned| **returned != Ty::External)
      {
        let returned = returned.clone();
        return self.declared_value(&returned);
      }
      if value != Ty::External {
        self.escape_expr(expr, &value);
      }
      return Ty::External;
    }
    if in_call || self.call_depth > 0 {
      return self.run_awaited(expr, value);
    }
    let (given, failures, may_fail) =
      self.as_outermost_call(|this| this.run_awaited(expr, value));
    let followed = Followed {
      fails: "this `await` fails",
      may_fail: "this `await` may fail",
      how: "following the coroutine",
    };
    self.report_followed(self.module.span(expr), failures, may_fail, &followed);
    given
  }

  /// Runs the body of `value`, written at `expr`: a coroutine, or one of several.
  fn run_awaited(&mut self, expr: ExprId, value: Ty) -> Ty {
    let call = CallArgs {
      call: expr,
      args: &[],
      arg_tys: Vec::new(),
      keywords: &[],
      keyword_tys: Vec::new(),
      handed: Handed::default(),
    };
    let outer_call = self.awaited_call.replace((self.current, expr));
    let outer_followed = std::mem::replace(&mut self.awaited_followed, false);
    let given = self.dispatch_call(expr, value, &None, false, &call);
    self.awaited_followed = outer_followed;
    self.awaited_call = outer_call;
    given
  }

  /// A coroutine that gives `returned` when it is awaited, of a function that is not the project's.
  pub(super) fn coroutine_of(&self, returned: Ty) -> Ty {
    match self.stub_object("types", "CoroutineType") {
      Ty::StubInstance(stub, _) => {
        Ty::StubInstance(stub, vec![Ty::External, Ty::External, returned])
      }
      made => made,
    }
  }

  /// Whether a value of type `ty` can be awaited, when that is certain either way.
  fn is_awaitable(&self, ty: &Ty) -> Option<bool> {
    if ty.is_coroutine() {
      return Some(true);
    }
    match &self.load(ty) {
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_)
      | Ty::StrAround(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::List(..)
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Range(_)
      | Ty::Module(_)
      | Ty::Function { .. }
      | Ty::BoundMethod { .. } => Some(false),
      Ty::StubInstance(stub, _) if &*stub.name == ASYNC_GENERATOR => Some(false),
      Ty::Instance { class, .. } => {
        match self.class_attribute(*class, "__await__") {
          Some(_) => None,
          None if self.is_opaque(*class) => None,
          None => Some(false),
        }
      }
      _ => None,
    }
  }

  /// Whether function `id` makes a coroutine where what it is bound to is called: it is a
  /// coroutine function, and no decorator puts something else in its place.
  fn makes_coroutines(&self, id: FuncId) -> bool {
    let def = self.def(id);
    def.is_coroutine && !def.is_decorated
  }

  /// Runs the body of `coroutine`, made with `made_with` (see [`TyCheck::make_coroutine`]), as
  /// awaiting it does.
  fn run_coroutine(&mut self, callee: ExprId, coroutine: &Ty, made_with: &Ty, call: &CallArgs<'_>) -> Ty {
    let Ty::Tuple(parts) = made_with else {
      unreachable!("a coroutine holds a tuple")
    };
    let [held, used] = parts.as_slice() else {
      unreachable!("a coroutine holds its call and whether it was used")
    };
    let items = match self.load(used) {
      Ty::List(_, Some(items)) if !self.stands_for_several(used) => Some(items.len()),
      _ => None,
    };
    match items {
      Some(0) => {
        self.use_up(used);
        self.call_partial(callee, held.clone(), false, call)
      }
      // `RuntimeError: cannot reuse already awaited coroutine`.
      Some(_) => {
        self.may_raise_anything();
        Ty::Never
      }
      // It may have run already, or may run elsewhere.
      None => {
        self.may_raise_anything();
        self.escape(coroutine);
        Ty::External
      }
    }
  }

  /// The coroutine that holds `used` has been awaited or closed: awaiting it again raises.
  fn use_up(&mut self, used: &Ty) {
    if let Ty::Ref(used) = used {
      let once = Ty::List(Box::new(Ty::None), Some(vec![Ty::None].into()));
      self.scope.heap.store(*used, once);
    }
  }

  /// Reports that no signature typeshed gives `name` takes the call at `span`. Those of a builtin
  /// function or method are what the Library Reference says it takes, on every version of Python 3:
  /// the call raises. Any other may take more than its stub says.
  fn report_stub_rejects(&mut self, name: &str, rule: Rule, reason: &str, span: TextRange) {
    let message = format!("`{name}` cannot be called this way: {reason}");
    // `builtins.len`, `builtins.list.append`: not a class, which may be called in more ways.
    let function = name.strip_prefix("builtins.").is_some_and(|name| {
      let class = name.split('.').next().unwrap_or(name);
      name.contains('.') || self.stdlib.class_named("builtins", class).is_none()
    });
    self.report(match function && !PY2_TAKES_MORE.contains(&name) {
      true => Diagnostic::new(rule, message, span),
      false => Diagnostic::new(Rule::MaybeArity, message, span).with_types_note(super::STUB_SIGNATURE_NOTE),
    });
  }

  /// Why calling builtin function `name`, or method `name` of every builtin value `object` may be,
  /// with `positional` arguments by position and `keywords`, raises: by what name it is known, and
  /// what is wrong. `None` where it may take the call, or what it is is not known.
  fn builtin_rejects(
    &self,
    object: Option<&Ty>,
    name: &str,
    positional: usize,
    keywords: &[(String, ExprId)],
  ) -> Option<(String, Rule, String)> {
    let class = match object.map(|object| object.undeclared().0) {
      None => None,
      Some(Ty::Union(members)) => {
        let rejects = |member| self.builtin_rejects(Some(member), name, positional, keywords);
        let each: Option<Vec<_>> = members.iter().map(rejects).collect();
        return each?.into_iter().next();
      }
      Some(object) => Some(match object {
        Ty::List(..) => "list",
        Ty::Set(_) => "set",
        Ty::Dict { .. } => "dict",
        Ty::Tuple(_) | Ty::TupleOf(_) => "tuple",
        Ty::Int(_) => "int",
        Ty::Float(_) => "float",
        Ty::Bool(_) => "bool",
        Ty::Ref(ObjectRef { kind, .. }) => match kind {
          ObjectKind::List => "list",
          ObjectKind::Set => "set",
          // One of a class built on `dict` (`OrderedDict`) may take more.
          ObjectKind::Dict if self.dict_class(object).is_none() => "dict",
          _ => return None,
        },
        _ => return None,
      }),
    };
    let known = self.builtin_signatures.borrow().get(class.unwrap_or_default()).and_then(|names| names.get(name).cloned());
    let signatures = known.unwrap_or_else(|| {
      let found = self.builtin_signature(class, name);
      let mut all = self.builtin_signatures.borrow_mut();
      all.entry(class.unwrap_or_default()).or_default().insert(name.to_string(), found.clone());
      found
    })?;
    let keywords: Vec<&str> = keywords.iter().map(|(keyword, _)| keyword.as_str()).collect();
    let mut first = None;
    for (def, skip) in signatures.iter() {
      let rejected = stub_binding(def, *skip, positional, &keywords).err()?;
      first.get_or_insert(rejected);
    }
    let (rule, reason) = first?;
    let name = match class {
      // One the stub has it inherit (`dict.update`) is its own all the same.
      Some(class) => format!("builtins.{class}.{name}"),
      None => format!("builtins.{name}"),
    };
    Some((name, rule, reason))
  }

  /// The signatures of method `name` of builtin class `class`, or of the builtin function `name`,
  /// each with how many of its parameters come before the arguments.
  fn builtin_signature(&self, class: Option<&str>, name: &str) -> Option<Signatures> {
    let item = match class {
      None => self.stdlib.item("builtins", name)?,
      Some(class) => {
        let StubItem::Class { source, class, .. } = self.stdlib.class_named("builtins", class)? else {
          return None;
        };
        match self.stdlib.instance_member(&source, class, name) {
          crate::stubs::InstanceMember::Method(method) => method,
          _ => return None,
        }
      }
    };
    let StubItem::Function { signatures, skips_first, .. } = item else {
      return None;
    };
    Some(widest_first(signatures, skips_first))
  }

  /// [`TyCheck::builtin_rejects`] for the call `call`, whose arguments are evaluated and which is
  /// reported if so. Not in what only Python 2 runs.
  fn builtin_call_rejected(
    &mut self,
    call: ExprId,
    object: Option<&Ty>,
    name: &str,
    args: &[ExprId],
    keywords: &[(String, ExprId)],
  ) -> bool {
    let Some((name, rule, reason)) = self.builtin_rejects(object, name, args.len(), keywords) else {
      return false;
    };
    let span = self.module.span(call);
    if self.on_python2() || self.module.names.py2_only.iter().any(|range| range.contains_range(span)) {
      return false;
    }
    for arg in args.iter().chain(keywords.iter().map(|(_, arg)| arg)) {
      self.infer_expr(*arg);
    }
    self.report_stub_rejects(&name, rule, &reason, span);
    true
  }

  /// Whether `value`, a function of the project or a method bound to one, is a coroutine
  /// function as `inspect.iscoroutinefunction` tells: written `async def`, with nothing set on
  /// it that marks it one. `None` for anything else, or where what is set on it is not known.
  fn written_async(&self, value: &Ty) -> Option<bool> {
    let id = match value {
      Ty::Function { id, .. } => *id,
      Ty::BoundMethod { function, .. } => match &**function {
        Ty::Function { id, .. } => *id,
        _ => return None,
      },
      _ => return None,
    };
    if !["_is_coroutine", "_is_coroutine_marker"]
      .iter()
      .all(|marker| self.function_dict_has(value, marker) == Some(Some(false)))
    {
      return None;
    }
    Some(self.def(id).is_coroutine)
  }

  fn call_stub(&mut self, stub: &crate::ty::StubRef, call: &CallArgs<'_>) -> Ty {
    // `sys.exc_info()` while an `except` handler runs, there or in what it calls: the exception
    // it handles, its class and its traceback, none of them `None` (Library Reference,
    // `sys.exc_info`).
    if &*stub.name == "sys.exc_info" && self.handling > self.scope.handling_floor {
      let floor = std::mem::replace(&mut self.scope.handling_floor, self.handling);
      let info = self.call_stub(stub, call);
      self.scope.handling_floor = floor;
      return match info {
        Ty::Tuple(items) => Ty::Tuple(items.iter().map(Ty::without_none).collect()),
        Ty::Declared(inner) => match *inner {
          Ty::Tuple(items) => Ty::Tuple(items.iter().map(Ty::without_none).collect()).declared(),
          other => other.declared(),
        },
        other => other,
      };
    }
    // `inspect.iscoroutinefunction(f)` and `asyncio.iscoroutinefunction(f)`, `f` a function of
    // the project or a method bound to one: whether it was written `async def`, unless it is
    // marked to be taken as one (`_is_coroutine`, `_is_coroutine_marker`) or what is set on it
    // is not known (Library Reference, `inspect`, `asyncio`).
    if matches!(&*stub.name, "inspect.iscoroutinefunction" | "asyncio.coroutines.iscoroutinefunction")
      && call.handed.is_empty()
      && call.keywords.is_empty()
      && let [function] = call.arg_tys.as_slice()
      && let Some(written) = self.written_async(function)
    {
      return Ty::Bool(Some(written));
    }
    // `asyncio.run(main())` runs the coroutine to its end, and gives what it returns.
    if &*stub.name == "asyncio.runners.run"
      && call.handed.is_empty()
      && let ([expr], [coroutine]) = (call.args, call.arg_tys.as_slice())
      && coroutine.is_coroutine()
    {
      return self.await_value(*expr, coroutine.clone(), true);
    }
    // `importlib.import_module("a.b")`, the name known: the module, imported as `import a.b`
    // imports it, `package` resolving a relative name.
    if &*stub.name == "importlib.import_module"
      && call.handed.is_empty()
      && let Some(first) = call.arg_tys.first()
      && let Some([name]) = super::call::literal_strs(first).as_deref()
    {
      let package = call.arg_tys.get(1).or_else(|| {
        call
          .keywords
          .iter()
          .position(|(keyword, _)| keyword == "package")
          .and_then(|index| call.keyword_tys.get(index))
      });
      let package = package.and_then(|package| match package {
        Ty::Str(Some(package)) => Some(package.clone()),
        _ => None,
      });
      if let Some(module) = self.import_named(name, package.as_deref()) {
        return module;
      }
    }
    // `functools.partial(func, *args, **keywords)`: calling what it makes calls `func` with
    // these first (Library Reference, `functools.partial`).
    if &*stub.name == "functools.partial"
      && let Some(made) = make_partial(stub, call)
    {
      return made;
    }
    if super::library::importlib::IMPORT_BY_NAME.contains(&&*stub.name) {
      // In a body checked where it is defined, the import is made where the function runs.
      let keywords: Vec<(String, Ty)> = call
        .keywords
        .iter()
        .zip(&call.keyword_tys)
        .map(|((keyword, _), ty)| (keyword.clone(), ty.clone()))
        .collect();
      let reach = self.reach_of_import(&stub.name, &call.arg_tys, &keywords);
      match self
        .scope
        .is_forgetting()
        .then(|| self.fn_stack.last().and_then(|ctx| ctx.func))
        .flatten()
      {
        Some(func) => {
          let reaches = self.imports_by_name_in_body.entry(func).or_insert_with(|| reach.clone());
          *reaches = match (reaches.take(), reach) {
            (Some(mine), Some(more)) => Some(std::rc::Rc::new(mine.union(&more).copied().collect())),
            _ => None,
          };
        }
        None => self.imported_by_name(&reach),
      }
      self.may_raise_import();
    }
    // The library's own code runs: it may raise anything. A method of a builtin class raises
    // only what builtins raise, where what it is given is a plain value whose methods it does
    // not run.
    let builtin = stub.name.starts_with("builtins.")
      && !matches!(&*stub.name, "builtins.__import__" | "builtins.exec" | "builtins.eval")
      && call
        .arg_tys
        .iter()
        .chain(&call.keyword_tys)
        .all(|ty| matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::None));
    // What raises `TypeError` for `None`, given it.
    if self.none_refused(&stub.name, call) {
      return Ty::Never;
    }
    if !builtin {
      self.may_raise_anything();
    }
    // What the library says the function does, where it says more than its stub: with the
    // arguments by position, those given by keyword put where their parameters are.
    if call.handed.is_empty()
      && let Some(positional) = self.by_position(stub, call)
      && let Some(made) = self.library_call(&stub.name, &positional)
    {
      return made;
    }
    // Something to call that the library says what calling does (`functools.lru_cache(32)`,
    // `functools.wraps(wrapped)`). What keywords say is not what calling it does.
    if call.handed.is_empty()
      && self.library_makes(&stub.name, call.arg_tys.len(), !call.keywords.is_empty())
    {
      for keyword in &call.keyword_tys {
        self.escape(keyword);
      }
      return Ty::Made(stub.clone(), Box::new(Ty::Tuple(call.arg_tys.clone())));
    }
    let item = self.stdlib.get(stub.id);
    let (signatures, skip, is_class, source, receiver, type_vars) = match &*item {
      StubItem::Function {
        signatures,
        skips_first,
        source,
        receiver,
        bindings,
        ..
      } => (
        signatures.clone(),
        usize::from(*skips_first),
        false,
        source.clone(),
        receiver.clone(),
        bindings.clone(),
      ),
      StubItem::Class {
        module,
        class,
        source,
        ..
      } => {
        // Calling the class makes an object of it, unless a metaclass decides otherwise.
        let makes_instances = self.stdlib.makes_instances_of(stub.id);
        let made = if makes_instances {
          Ty::StubInstance(stub.clone(), Vec::new())
        } else {
          Ty::External
        };
        match makes_instances.then(|| self.stdlib.constructor(module, class)).flatten() {
          Some(signatures) => (signatures, 1, true, source.clone(), Some(made), Vec::new()),
          None => {
            self.escape_args(call);
            return made;
          }
        }
      }
    };
    // A method of the standard library run on an object of the project, which it inherits:
    // the library's code is not followed, and may call any method of the object
    // (`Thread.start` runs `run`, `NodeVisitor.visit` the `visit_...` one), or change it.
    if let Some(receiver) = &receiver
      && self.class_of(receiver).is_some()
    {
      self.escape(receiver);
    }
    let name = item.name().to_string();
    let keywords: Vec<&str> = call.keywords.iter().map(|(k, _)| k.as_str()).collect();
    let bindings: Vec<StubBinding> = signatures
      .iter()
      .map(|def| stub_binding(def, skip, call.args.len(), &keywords))
      .collect();
    let span = self.module.span(call.call);
    let py2_only = self
      .module
      .names
      .py2_only
      .iter()
      .any(|range| range.contains_range(span));
    let accepted: Vec<(&hir::FunctionDef, &Vec<Option<usize>>)> = signatures
      .iter()
      .zip(&bindings)
      .filter_map(|(def, binding)| binding.as_ref().ok().map(|binding| (*def, binding)))
      .collect();
    if accepted.is_empty() {
      if !py2_only && let Some(Err((rule, reason))) = bindings.first() {
        self.report_stub_rejects(&name, *rule, reason, span);
      }
      self.escape_args(call);
      return Ty::External;
    }
    let arguments: Vec<(ExprId, Ty)> = call
      .args
      .iter()
      .copied()
      .zip(call.arg_tys.iter().cloned())
      .chain(
        call
          .keywords
          .iter()
          .map(|(_, arg)| *arg)
          .zip(call.keyword_tys.iter().cloned()),
      )
      .collect();
    // For each signature that takes the call, what it declares each argument's parameter to
    // be, its aliases followed, and whether that certainly leaves out `None`.
    let declared: Vec<Vec<StubParam>> = accepted
      .iter()
      .map(|(def, binding)| {
        let mut per_argument = vec![StubParam::default(); arguments.len()];
        for (param, bound) in def.params.iter().skip(skip).zip(binding.iter()) {
          if let (Some(position), Some(annotation)) = (bound, &param.annotation) {
            let declared = self.stdlib.parameter(&source, annotation);
            per_argument[*position] = StubParam {
              ty: self.resolve_at(None, &declared.0),
              name: param.name.clone(),
              written: annotation.to_string(),
              rejects_none: declared.1,
            };
          }
        }
        per_argument
      })
      .collect();
    // `None`, or a value that is `None` on some path: a union is checked member by member.
    let may_be_none = |ty: &Ty| match self.load(ty.undeclared().0) {
      Ty::None => true,
      Ty::Union(members) => members
        .iter()
        .any(|member| matches!(self.load(member.undeclared().0), Ty::None)),
      _ => false,
    };
    let misfits = |param: &StubParam, ty: &Ty| {
      self.fits(ty, &param.ty) == Some(false) || (param.rejects_none && may_be_none(ty))
    };
    // An argument every signature that takes the call declares it does not fit.
    let rejected = declared.iter().all(|per_argument| {
      per_argument
        .iter()
        .zip(&arguments)
        .any(|(param, (_, ty))| misfits(param, ty))
    });
    // The signatures that say what it returns: the first the arguments fit (PEP 484), where which that
    // is can be told, and otherwise every one that may take the call.
    let fitting: Vec<usize> = (0..accepted.len())
      .filter(|at| !declared[*at].iter().zip(&arguments).any(|(param, (_, ty))| misfits(param, ty)))
      .collect();
    let told = |at: usize| {
      arguments.iter().enumerate().all(|(position, (_, ty))| {
        let param = &declared[at][position];
        fitting.iter().all(|other| declared[*other][position].written == param.written)
          || self.fits(ty, &param.ty) == Some(true)
      })
    };
    let taking: Vec<usize> = match fitting.first() {
      Some(first) if told(*first) => vec![*first],
      Some(_) => fitting,
      None => (0..accepted.len()).collect(),
    };
    let iterated_at = |position: usize| {
      declared
        .iter()
        .all(|per_argument| matches!(per_argument[position].ty, Ty::Iterable(_) | Ty::Iterator(_)))
    };
    // Where a count is looked at first, one that will not do raises something else (`ValueError`), or
    // ends it there (`tee(items, 0)`).
    let counted = |(position, (_, ty)): (usize, &(ExprId, Ty))| {
      iterated_at(position) || matches!(ty, Ty::None | Ty::Int(Some(1..=0x7fff_ffff)))
    };
    let goes_through = GO_THROUGH_NOW.contains(&name.as_str())
      && (!COUNT_FIRST.contains(&name.as_str()) || arguments.iter().enumerate().all(counted));
    if goes_through && !py2_only {
      for (position, (expr, ty)) in arguments.iter().enumerate() {
        if iterated_at(position) && self.has_no_iterator(ty) {
          self.cannot_go_through(*expr, ty);
          self.escape_args(call);
          return Ty::Never;
        }
      }
    }
    if rejected && !py2_only {
      let first = declared[0]
        .iter()
        .zip(&arguments)
        .find(|(param, (_, ty))| misfits(param, ty))
        .map(|(param, argument)| {
          (
            (param.name.clone(), param.written.clone()),
            argument.clone(),
          )
        });
      if let Some(((param, annotation), (expr, ty))) = first
        && !self.reads_declared_any(expr)
      {
        let message = format!(
          "`{}` is passed as `{param}` of `{name}`, which is declared `{annotation}`",
          self.show(&ty)
        );
        let expr_span = self.module.span(expr);
        self.report(
          Diagnostic::new(Rule::Annotation, message, expr_span)
            .with_types_note(super::STUB_SIGNATURE_NOTE),
        );
      }
    }
    // A parameter of the function being defined, passed where every signature needs
    // something it can iterate over or call: the function needs it too, as far as the stub
    // is right.
    // A builtin function is gone through as `constrain_builtin_args` says; a method of a builtin
    // value that takes in every item does so to the end.
    let builtin_function = name.strip_prefix("builtins.").is_some_and(|rest| !rest.contains('.'));
    let to_the_end = name.starts_with("builtins.")
      && matches!(hir::last(&name), "join" | "extend" | "update" | "writelines" | "union" | "difference" | "intersection");
    for (position, (expr, _)) in arguments.iter().enumerate() {
      let Expr::Name(param) = &self.module.exprs[*expr] else {
        continue;
      };
      let iterated = iterated_at(position);
      if iterated && !builtin_function {
        self.go_through(param, *expr, to_the_end);
      }
      if !self.scope.is_open_param(param) {
        continue;
      }
      let each = |test: fn(&Ty) -> bool| {
        declared
          .iter()
          .all(|per_argument| test(&per_argument[position].ty))
      };
      let required = if iterated {
        // Python itself says so where the function is one of those: nothing rests on the stub.
        self.scope.constrain_param_elements(param, &Ty::External) && !goes_through
      } else if each(|ty| matches!(ty, Ty::Callable { .. })) {
        let callable = Ty::Callable {
          params: None,
          keywords: Vec::new(),
          ret: Box::new(Ty::External),
        };
        self.scope.constrain_param_as(param, CALL, callable);
        true
      } else {
        false
      };
      if required && let Some(ctx) = self.fn_stack.last_mut() {
        ctx.stub_constrained.insert(param.clone());
      }
    }
    // Declared to give back the class it is handed (`(cls: type[_T]) -> type[_T]`, as
    // `functools.total_ordering` is, or `(f: _T) -> _T`, as `typing.final`, `enum.unique` and
    // `typing.runtime_checkable` are, handed a class): that class, a class of the project's, not
    // handed on. What those add to it is dunders (the comparisons
    // `total_ordering` writes), which reads and operators already take a class may have.
    // Everything else handed to it is handed on.
    let gives_back: Option<Vec<usize>> = accepted
      .iter()
      .map(|(def, binding)| {
        let returns = def.returns.as_ref()?.to_string();
        let var = match returns.strip_prefix("type[") {
          Some(inner) => inner.strip_suffix(']')?,
          None => returns.as_str(),
        };
        if !self.stdlib.is_type_var(&source, var, 0) {
          return None;
        }
        def
          .params
          .iter()
          .skip(skip)
          .zip(binding.iter())
          .find_map(|(param, bound)| {
            (param.annotation.as_ref()?.to_string() == returns).then_some(*bound)?
          })
      })
      .collect();
    if !is_class
      && let Some(positions) = gives_back
      && let Some((&position, rest)) = positions.split_first()
      && rest.iter().all(|other| *other == position)
      && let Some((_, given @ Ty::Class { .. })) = arguments.get(position)
    {
      let given = given.clone();
      for (at, (arg, ty)) in arguments.iter().enumerate() {
        if at != position {
          self.escape_expr(*arg, ty);
        }
      }
      return given;
    }
    // A callable whose signature is read, and nothing else, is not handed on.
    match (call.arg_tys.as_slice(), call.handed.is_empty()) {
      ([callable], true) if self.read_signature(&stub.name, callable) => {
        let keywords: Vec<(ExprId, Ty)> = call
          .keyword_args()
          .map(|(_, arg, ty)| (arg, ty.clone()))
          .collect();
        for (arg, ty) in keywords {
          self.escape_expr(arg, &ty);
        }
      }
      _ => self.escape_args(call),
    }
    // Declared never to return, by every signature that takes the call.
    let never = accepted.iter().all(|(def, _)| {
      !def.is_coroutine && def.returns.as_ref().is_some_and(|annotation| {
        let written = annotation.to_string();
        matches!(written.rsplit('.').next(), Some("NoReturn" | "Never"))
      })
    });
    if never && !is_class {
      return Ty::Never;
    }
    if is_class {
      return if self.stdlib.makes_instances_of(stub.id) {
        Ty::StubInstance(stub.clone(), Vec::new())
      } else {
        Ty::External
      };
    }
    // What it returns, as those signatures that take the arguments say.
    let returns: Vec<Ty> = taking
      .iter()
      .map(|at| &accepted[*at])
      .map(|(def, _)| {
        def.returns.as_ref().map_or(Ty::External, |annotation| {
          self.stub_type(&source, annotation, receiver.as_ref(), &type_vars)
        })
      })
      .collect();
    // Signatures that differ in what the type variables of a class stand for
    // (`Match[str]`, `Match[bytes]`) agree on the class.
    let returns: Vec<Ty> = if returns.windows(2).all(|pair| pair[0] == pair[1]) {
      returns
    } else {
      returns
        .into_iter()
        .map(|ty| without_type_arguments(&ty))
        .collect()
    };
    let returned = match returns.split_first() {
      Some((first, rest)) if rest.iter().all(|other| other == first) => first.clone(),
      _ => Ty::External,
    };
    // Written `async def`: calling it gives a coroutine, and awaiting that what it declares.
    if accepted.iter().all(|(def, _)| def.is_coroutine) {
      let called = name.rsplit('.').next().unwrap_or(&name).to_string();
      self.coroutine_made = Some((self.current, call.call, called));
      let made = self.coroutine_of(returned);
      return self.declared_value(&made);
    }
    match returned {
      Ty::External => Ty::External,
      returned => {
        let value = self.declared_value(&returned);
        if MAKE_NEW.contains(&name.as_str()) {
          self.scope.heap.made_now(&value);
        }
        value
      }
    }
  }
}

/// Those of [`GO_THROUGH_NOW`] that look at a count they are given before they ask for the iterator.
const COUNT_FIRST: &[&str] = &[
  "collections.deque",
  "itertools.combinations",
  "itertools.combinations_with_replacement",
  "itertools.islice",
  "itertools.tee",
];

/// The methods of a set that go through each argument they are given.
const SET_METHODS_OF_ITERABLES: &[&str] = &[
  "difference",
  "difference_update",
  "intersection",
  "intersection_update",
  "isdisjoint",
  "issubset",
  "issuperset",
  "symmetric_difference",
  "symmetric_difference_update",
  "union",
  "update",
];

/// Functions of the standard library written in C that ask what they are given to go through for its
/// iterator as they are called, whatever they do with it later: given what has none, the call raises
/// `TypeError` (3.3.7). As CPython 3.8 to 3.14 do; the spec program `gone_through_by_the_library.py` asks each.
/// Not those that ask only when gone through themselves (`itertools.chain`, `heapq.merge`), nor what
/// takes `None` for nothing (`collections.Counter`).
pub(crate) const GO_THROUGH_NOW: &[&str] = &[
  "_functools.reduce",
  "builtins.bytes.join",
  "builtins.dict.fromkeys",
  "builtins.list.extend",
  "builtins.str.join",
  "collections.deque",
  "collections.deque.extend",
  "collections.deque.extendleft",
  "functools.reduce",
  "itertools.accumulate",
  "itertools.chain.from_iterable",
  "itertools.combinations",
  "itertools.combinations_with_replacement",
  "itertools.compress",
  "itertools.cycle",
  "itertools.dropwhile",
  "itertools.filterfalse",
  "itertools.groupby",
  "itertools.islice",
  "itertools.pairwise",
  "itertools.permutations",
  "itertools.starmap",
  "itertools.takewhile",
  "itertools.tee",
  "math.fsum",
  "math.prod",
];

/// Functions and methods of the builtins that give a new object each time they are called, as
/// Python documents them: the list `sorted` and the `split` methods give, a container's copy.
const MAKE_NEW: &[&str] = &[
  "builtins.sorted",
  "builtins.str.split",
  "builtins.str.rsplit",
  "builtins.str.splitlines",
  "builtins.bytes.split",
  "builtins.bytes.rsplit",
  "builtins.bytes.splitlines",
  "builtins.list.copy",
  "builtins.dict.copy",
  "builtins.set.copy",
];

/// `ty` with what the type variables of each stub class in it stand for left unknown.
fn without_type_arguments(ty: &Ty) -> Ty {
  match ty {
    Ty::StubInstance(stub, _) => Ty::StubInstance(stub.clone(), Vec::new()),
    Ty::Union(members) => Ty::union(members.iter().map(without_type_arguments)),
    other => other.clone(),
  }
}

impl<'m> TyCheck<'m> {
  /// Where the findings stand now: see [`Self::take_findings`].
  pub(super) fn findings_mark(&self) -> FindingsMark {
    FindingsMark {
      reported: self
        .diagnostics
        .iter()
        .map(|bundle| bundle.items.len())
        .collect(),
      failures: self.call_failures.len(),
      may_fail: self.call_may_fail.len(),
    }
  }

  /// What was found since `mark`, taken out.
  pub(super) fn take_findings(&mut self, mark: &FindingsMark) -> Findings {
    let mut reported = Vec::new();
    for (module, bundle) in self.diagnostics.iter_mut().enumerate() {
      let since = mark.reported.get(module).copied().unwrap_or(0);
      if bundle.items.len() > since {
        let taken = bundle.items.split_off(since);
        reported.extend(taken.into_iter().map(|diagnostic| (module, diagnostic)));
      }
    }
    let failures = self
      .call_failures
      .split_off(mark.failures.min(self.call_failures.len()));
    let may_fail = self
      .call_may_fail
      .split_off(mark.may_fail.min(self.call_may_fail.len()));
    Findings {
      reported,
      failures,
      may_fail,
    }
  }

  /// Puts back what every one of several callees found, as the first found it: proven only
  /// where it is for each of them.
  pub(super) fn keep_common_findings(&mut self, found_by_each: Vec<Findings>) {
    let mut each = found_by_each.into_iter();
    let Some(first) = each.next() else {
      return;
    };
    let rest: Vec<Findings> = each.collect();
    let common = |list: Found, pick: &dyn Fn(&Findings) -> &Found| -> Found {
      list
        .into_iter()
        .filter_map(|(module, mut diagnostic)| {
          for other in &rest {
            let (_, other) = pick(other).iter().find(|(other_module, other)| {
              *other_module == module
                && other.span == diagnostic.span
                && other.rule.problem() == diagnostic.rule.problem()
            })?;
            if diagnostic.is_error() && !other.is_error() {
              diagnostic = other.clone();
            }
          }
          Some((module, diagnostic))
        })
        .collect()
    };
    let reported = common(first.reported, &|found| &found.reported);
    let failures = common(first.failures, &|found| &found.failures);
    let may_fail = common(first.may_fail, &|found| &found.may_fail);
    for (module, diagnostic) in reported {
      self.diagnostics[module].items.push(diagnostic);
    }
    self.call_failures.extend(failures);
    self.call_may_fail.extend(may_fail);
  }

  /// Whether `callee` is the function whose definition is being inferred, called in its own
  /// body.
  fn calls_itself(&self, callee: &Ty) -> bool {
    self.call_depth == 0
      && matches!(callee, Ty::Function { id, .. }
        if self.fn_stack.last().and_then(|ctx| ctx.func) == Some(*id))
  }

  /// Notes call `callee(args)`, whose callee is not known here, to be checked once every
  /// class and module is: `self.method(...)` in a method checked on its own, or in a function
  /// nested in one, and a function the module defines further down.
  fn note_late_call(
    &mut self,
    call: ExprId,
    callee: ExprId,
    args: &'m [ExprId],
    arg_tys: Vec<Ty>,
    keywords: &'m [(String, ExprId)],
    keyword_tys: Vec<Ty>,
  ) {
    if self.call_depth > 0 || self.quiet > 0 {
      return;
    }
    let module = self.module;
    let callee = match &module.exprs[callee] {
      Expr::Attribute { object, attr } if matches!(&module.exprs[*object], Expr::Name(name) if name == "self") =>
      {
        // The method whose `self` it is: the nearest function around with a `self`.
        let method = self.fn_stack.iter().rev().find_map(|ctx| {
          let func = ctx.func?;
          let def = self.def(func);
          def
            .params
            .iter()
            .any(|param| param.name == "self")
            .then_some((func, def))
        });
        let Some((func, def)) = method else {
          return;
        };
        let Some(class) = self.functions[func].class else {
          return;
        };
        if def.params.first().is_none_or(|first| first.name != "self") || def.is_decorated {
          return;
        }
        LateCallee::Method {
          class,
          attr: attr.clone(),
        }
      }
      // In a function: at module level the name is not bound yet when the call runs. Or the
      // function itself, whose requirements are not known until its body is.
      Expr::Name(name)
        if (self.scope.lookup(name).is_none()
          || self
            .scope
            .lookup(name)
            .is_some_and(|held| self.calls_itself(held)))
          && self.fn_stack.last().is_some_and(|ctx| ctx.func.is_some()) =>
      {
        LateCallee::Global(name.clone())
      }
      _ => return,
    };
    let caught = self
      .catching
      .iter()
      .any(|frame| frame.catches.catches(Rule::Arity));
    let constraint_caught = self
      .catching
      .iter()
      .any(|frame| frame.catches.catches(Rule::DuckConstraint));
    self.late_calls.push(LateCall {
      module: self.current,
      call,
      callee,
      args,
      arg_tys,
      keywords,
      keyword_tys,
      caught,
      constraint_caught,
    });
  }

  /// [`Self::check_swapped`] for the calls [`Self::note_late_call`] noted, and for a
  /// function's, whether the arguments fit it.
  pub(super) fn check_late_calls(&mut self) {
    let here = (self.module, self.current);
    for call in std::mem::take(&mut self.late_calls) {
      let (name, found, skip) = match &call.callee {
        // The method as the class's body defines it, or a base's: what its parameters are
        // called is what is asked, whether or not something replaces it later.
        LateCallee::Method { class, attr } => (
          attr,
          self.classes[*class]
            .mro
            .iter()
            .find_map(|base| self.classes[*base].attrs.get(attr))
            .cloned(),
          1,
        ),
        LateCallee::Global(name) if !self.modules[call.module].rebound_names.contains(name) => (
          name,
          self.scope.module_variable(call.module, name).cloned(),
          0,
        ),
        LateCallee::Global(_) => continue,
      };
      // A `classmethod` drops its first parameter as a method does; a `staticmethod` keeps it.
      let (function, skip) = match found {
        Some(function @ Ty::Function { .. }) => (function, skip),
        Some(Ty::Descriptor(kind @ (DescriptorKind::Class | DescriptorKind::Static), function))
          if matches!(&call.callee, LateCallee::Method { .. }) =>
        {
          if !matches!(*function, Ty::Function { .. }) {
            continue;
          }
          (*function, usize::from(kind == DescriptorKind::Class))
        }
        _ => continue,
      };
      let Ty::Function { id, .. } = function else {
        unreachable!("only functions are kept");
      };
      if matches!(&call.callee, LateCallee::Global(_))
        && self.makes_coroutines(id)
      {
        self.note_dropped_late(call.module, call.call, id);
      }
      self.current = call.module;
      self.module = &self.modules[call.module];
      // Each call rests on what its own arguments do, not on what the one before did.
      self.relied_on_declared.set(false);
      self.callee_relied = false;
      if matches!(&call.callee, LateCallee::Global(_)) && !call.caught {
        let call_args = CallArgs {
          call: call.call,
          args: call.args,
          arg_tys: call.arg_tys,
          keywords: call.keywords,
          keyword_tys: call.keyword_tys,
          handed: Handed::default(),
        };
        if self.bind_args(name, id, skip, &call_args).is_none() {
          continue;
        }
        if !call.constraint_caught
          && let Some(problem) = self.late_call_problem(&function, skip, &call_args)
        {
          self.report_late_problem(name, &function, problem);
        }
      }
      let positional = positional_params(self.def(id), skip, call.args);
      if positional.len() >= 2 {
        self.check_swapped(name, &positional);
      }
    }
    (self.module, self.current) = here;
    self.relied_on_declared.set(false);
    self.callee_relied = false;
  }

  /// Two positional arguments of a call each named after the parameter the other is passed
  /// as: `f(sigspec, func)` for `def f(func, sigspec)`. Likely a mistake, though nothing goes
  /// wrong that can be shown: a warning. `positional` is each parameter given a positional
  /// argument, with the argument.
  fn check_swapped(&mut self, callee_name: &str, positional: &[(&str, ExprId)]) {
    let module = self.module;
    // Each one whose argument is a name, or an attribute: that name.
    let given: Vec<(&str, &str, ExprId)> = positional
      .iter()
      .filter_map(|(param, arg)| {
        let name = match &module.exprs[*arg] {
          Expr::Name(name) | Expr::Attribute { attr: name, .. } => name.as_str(),
          _ => return None,
        };
        Some((*param, name, *arg))
      })
      .collect();

    for (i, (first_param, first, first_arg)) in given.iter().enumerate() {
      for (second_param, second, second_arg) in &given[i + 1..] {
        if first != second_param || second != first_param || opposites(first, second) {
          continue;
        }
        // It is what the call is, whatever the arguments are: kept from a call followed
        // inside another one too, where `self.method` is known, as it may not be in the
        // method checked on its own.
        if self.quiet > 0 {
          return;
        }
        let span = module.span(*first_arg).cover(module.span(*second_arg));
        let reported = &mut self.diagnostics[self.current];
        if reported
          .items
          .iter()
          .any(|known| known.span == span && known.rule == Rule::SwappedArguments)
        {
          continue;
        }
        reported.push(
          Diagnostic::new(
            Rule::SwappedArguments,
            format!(
              "the arguments to `{callee_name}` look swapped: `{first}` is passed as \
               `{first_param}`, and `{second}` as `{second_param}`"
            ),
            span,
          )
          .with_note(SWAPPED_NOTE),
        );
      }
    }
  }
}

/// Said of `type::swapped-arguments`.
const SWAPPED_NOTE: &str =
  "a likely mistake: each argument is named after the parameter the other is passed as";

/// Pairs of words that name the two ends of one relation, which is often walked either way on
/// purpose: an undo passes `new_model` as `old_model`, a mirror image `target` as `source`.
const OPPOSITES: &[(&str, &str)] = &[
  ("old", "new"),
  ("source", "target"),
  ("source", "dest"),
  ("source", "destination"),
  ("src", "dst"),
  ("src", "dest"),
  ("from", "to"),
  ("left", "right"),
  ("lhs", "rhs"),
  ("l", "r"),
  ("first", "second"),
  ("start", "end"),
  ("start", "stop"),
  ("begin", "end"),
  ("min", "max"),
  ("lo", "hi"),
  ("low", "high"),
  ("lower", "upper"),
  ("parent", "child"),
  ("before", "after"),
  ("head", "tail"),
  ("prev", "next"),
  ("a", "b"),
  ("x", "y"),
  ("this", "other"),
  ("self", "other"),
  ("forward", "backward"),
  ("forwards", "backwards"),
  ("input", "output"),
  ("in", "out"),
  ("inner", "outer"),
  ("sender", "receiver"),
  ("local", "remote"),
];

/// Whether names `a` and `b` differ only in a pair of [`OPPOSITES`]: `old_model` and
/// `new_model`, `lhs` and `rhs`.
fn opposites(a: &str, b: &str) -> bool {
  let a: Vec<String> = a.split('_').map(str::to_lowercase).collect();
  let b: Vec<String> = b.split('_').map(str::to_lowercase).collect();
  if a.len() != b.len() {
    return false;
  }
  let differing: Vec<(&String, &String)> = a.iter().zip(&b).filter(|(a, b)| a != b).collect();
  match differing.as_slice() {
    [(a, b)] => OPPOSITES
      .iter()
      .any(|(one, other)| (a == one && b == other) || (a == other && b == one)),
    _ => false,
  }
}

/// What a stub function's parameter declares, as an argument it is given is checked against.

#[derive(Clone)]
struct StubParam {
  ty: Ty,
  name: String,
  /// The annotation as the stub writes it.
  written: String,
  /// `None` is certainly not of the declared type.
  rejects_none: bool,
}

impl Default for StubParam {
  fn default() -> Self {
    StubParam {
      ty: Ty::External,
      name: String::new(),
      written: String::new(),
      rejects_none: false,
    }
  }
}

/// How a call with `positional` positional arguments and these keywords falls on the
/// parameters of stub function `def`, after the first `skip`: for each named parameter, the
/// argument it gets, positional ones first and then the keywords, in order. The reason, if
/// it does not fit.
fn stub_binding(
  def: &hir::FunctionDef,
  skip: usize,
  positional: usize,
  keywords: &[&str],
) -> StubBinding {
  let Some(params) = def.params.get(skip..) else {
    return if def.has_varargs {
      Ok(Vec::new())
    } else {
      Err((Rule::Arity, "it takes no arguments".to_string()))
    };
  };
  // A name such as `__x` is positional only, by an older convention of stubs.
  let positional_only = |param: &hir::Param| {
    param.kind == ParamKind::PositionalOnly
      || (param.name.starts_with("__") && !param.name.ends_with("__"))
  };
  let mut bound: Vec<Option<usize>> = vec![None; params.len()];
  let by_position: Vec<usize> = params
    .iter()
    .enumerate()
    .filter(|(_, param)| param.kind != ParamKind::KeywordOnly)
    .map(|(index, _)| index)
    .collect();
  for argument in 0..positional {
    match by_position.get(argument) {
      Some(index) => bound[*index] = Some(argument),
      None if def.has_varargs => {}
      None => {
        let takes = by_position.len();
        let reason = format!("it takes at most {takes} positional argument(s), but {positional} were given");
        return Err((Rule::Arity, reason));
      }
    }
  }
  for (offset, keyword) in keywords.iter().enumerate() {
    let index = params
      .iter()
      .position(|param| param.name == *keyword && !positional_only(param));
    match index {
      Some(index) if bound[index].is_some() => {
        return Err((Rule::KeywordArgument, format!("`{keyword}` is given twice")));
      }
      Some(index) => bound[index] = Some(positional + offset),
      None if def.has_kwargs => {}
      None => return Err((Rule::KeywordArgument, format!("it takes no argument named `{keyword}`"))),
    }
  }
  if let Some((param, _)) = params
    .iter()
    .zip(&bound)
    .find(|(param, bound)| bound.is_none() && !param.has_default)
  {
    return Err((Rule::MissingArgument, format!("it is missing `{}`", param.name)));
  }
  Ok(bound)
}

/// Builtin classes an object of a class of the project is never an instance of, unless the
/// class inherits from something outside the project.
/// The method resolution order of builtin class `name` (`builtins.str`), as Python 3 has it:
/// the class and `object`, with `int` between them for `bool`. `None` for anything else.
fn builtin_mro(name: &str) -> Option<&'static [&'static str]> {
  let name = name.strip_prefix("builtins.")?;
  Some(match name {
    "object" => &["object"],
    "bool" => &["bool", "int", "object"],
    "str" => &["str", "object"],
    "bytes" => &["bytes", "object"],
    "int" => &["int", "object"],
    "float" => &["float", "object"],
    "complex" => &["complex", "object"],
    "list" => &["list", "object"],
    "tuple" => &["tuple", "object"],
    "dict" => &["dict", "object"],
    "set" => &["set", "object"],
    "frozenset" => &["frozenset", "object"],
    "bytearray" => &["bytearray", "object"],
    _ => return None,
  })
}

pub(super) const BUILTIN_CLASSES: &[&str] = &[
  "list",
  "tuple",
  "dict",
  "set",
  "frozenset",
  "str",
  "bytes",
  "bytearray",
  "int",
  "float",
  "complex",
  "bool",
  "range",
  "slice",
  "memoryview",
  "type",
];

impl TyCheck<'_> {
  /// Whether `isinstance` asks class `id` nothing but what a class of the standard library does: every
  /// class it inherits from is known, and none of the project's has a hook for it.
  fn checks_as_abstract_only(&self, id: usize) -> bool {
    let plain = |base: &usize| {
      let info = &self.classes[*base];
      let hooked = ["__subclasshook__", "__metaclass__"].iter().any(|name| info.attrs.contains_key(*name));
      info.library_bases.is_some() && !info.replaced && !info.set_by_name && !hooked
    };
    self.classes[id].metaclass.is_none() && self.classes[id].mro.iter().all(plain)
  }

  /// `isinstance(object, class)`, when it is known: `class` (written as `class_expr`) is a
  /// class of the project, a builtin class, or a tuple of those.
  pub(super) fn instance_of(&self, object: &Ty, class_expr: ExprId, class: &Ty) -> Option<bool> {
    // One of several objects: known when the answer is the same for each, and none of them
    // was taken on trust from an annotation.
    if let Ty::Union(members) = object {
      if members
        .iter()
        .any(|member| self.scope.heap.is_declared(member))
      {
        return None;
      }
      return same_for_each(
        members
          .iter()
          .map(|member| self.instance_of(member, class_expr, class)),
      );
    }
    // A dict of a class built on `dict`: an instance of that class and what it inherits from,
    // and of no class of the project.
    if let Some(own) = self.dict_class(object)
      && !matches!(class, Ty::Tuple(_))
    {
      return match (own?, class) {
        (_, Ty::Class { .. }) => Some(false),
        (Ty::Stub(own), Ty::Stub(stub)) => Some(own.id == stub.id || self.stdlib.inherits(own.id, stub.id)),
        _ => None,
      };
    }
    // A `dict` itself, against a class the standard library builds on `dict`: not one.
    if !self.scope.heap.is_declared(object)
      && matches!(self.load(object), Ty::Dict { .. })
      && let Ty::Stub(stub) = class
      && let Some(Ty::Stub(dict)) = self
        .stdlib
        .class_named("builtins", "dict")
        .map(|dict| self.stdlib.value(dict))
      && stub.id != dict.id
      && self.stdlib.inherits(stub.id, dict.id)
    {
      return Some(false);
    }
    let module = self.module;
    if let Expr::Tuple(items) = &module.exprs[class_expr] {
      let Ty::Tuple(tys) = class else {
        return None;
      };
      let each: Vec<Option<bool>> = items
        .iter()
        .zip(tys)
        .map(|(item, ty)| self.instance_of(object, *item, ty))
        .collect();
      return if each.contains(&Some(true)) {
        Some(true)
      } else if each.iter().all(|known| *known == Some(false)) {
        Some(false)
      } else {
        None
      };
    }
    // A tuple of classes the module holds under a name it binds once, at its top level:
    // `isinstance(value, multi_types)`.
    if let (Expr::Name(name), Ty::Tuple(tys)) = (&module.exprs[class_expr], class)
      && let Some(items) = module_tuple(module, name)
      && items.len() == tys.len()
    {
      let each: Vec<Option<bool>> = items
        .iter()
        .zip(tys)
        .map(|(item, ty)| self.instance_of(object, *item, ty))
        .collect();
      return if each.contains(&Some(true)) {
        Some(true)
      } else if each.iter().all(|known| *known == Some(false)) {
        Some(false)
      } else {
        None
      };
    }
    // A tuple of classes held as a value however it was made (joined from two paths, given
    // as an argument): an instance of any of them. Each is a class as a value, not a name.
    if let Ty::Tuple(tys) = class
      && !matches!(&module.exprs[class_expr], Expr::Name(name) if self.scope.lookup(name).is_none())
    {
      let each: Vec<Option<bool>> = tys
        .iter()
        .map(|ty| self.instance_of(object, class_expr, ty))
        .collect();
      return if each.contains(&Some(true)) {
        Some(true)
      } else if each.iter().all(|known| *known == Some(false)) {
        Some(false)
      } else {
        None
      };
    }
    // A builtin class, written by its own name or held as a value (`basestring = str`).
    // Python 2's `basestring`, which every string is an instance of and nothing else, is
    // `str` here.
    let builtin_class: Option<&str> = match (&module.exprs[class_expr], class) {
      (Expr::Name(name), _)
        if self.scope.lookup(name).is_none() && !module.bound_names.contains(name) =>
      {
        Some(match name.as_str() {
          "basestring" => "str",
          name => name,
        })
      }
      (_, Ty::Stub(stub)) => stub
        .name
        .strip_prefix("builtins.")
        .filter(|name| BUILTIN_CLASSES.contains(name)),
      _ => None,
    };
    // Everything is an `object`, and every class a `type`.
    if let Some(name) = builtin_class {
      match (name, object) {
        ("object", _) => return Some(true),
        ("type", Ty::Class { .. }) => return Some(true),
        // A class is an instance of its metaclass, which derives from `type`, and never also
        // from one of these: each lays its instances out in a way `type` cannot share, and
        // Python refuses the metaclass (peewee's `isinstance(model, str)` for `'self'`).
        (name, Ty::Class { .. }) if BUILTIN_CLASSES.contains(&name) => return Some(false),
        _ => {}
      }
    }
    // A class, against a class of the project that is not a metaclass, nor inherits from
    // anything outside the project: never an instance of it.
    if let (Ty::Class { .. }, Ty::Class { id: other, .. }) = (object, class)
      && !self.classes[*other].checks_instances
      && !self.is_opaque(*other)
      && self.classes[*other]
        .mro
        .iter()
        .all(|base| !self.classes[*base].outside && !self.classes[*base].metatype)
    {
      return Some(false);
    }
    // A class, against a metaclass of the project: an instance of it if that is what made it.
    if let (Ty::Class { id: made, .. }, Ty::Class { id: metaclass, .. }) = (object, class)
      && self.classes[*metaclass].metatype
      && !self.classes[*metaclass].checks_instances
      && !self.classes[*made].outside
    {
      return Some(
        self.classes[*made]
          .metaclass
          .is_some_and(|made_by| self.classes[made_by].mro.contains(metaclass)),
      );
    }
    // An object of a builtin class the checker holds as its stub's (a `bytes` literal, the
    // `slice` an object's `__getitem__` is handed), against a builtin class: that class, and
    // `int` for a `bool`.
    if let Ty::StubInstance(stub, _) = self.load(object)
      && let Some(own) = stub.name.strip_prefix("builtins.")
      && BUILTIN_CLASSES.contains(&own)
      && let Some(name) = builtin_class
      && BUILTIN_CLASSES.contains(&name)
    {
      return Some(own == name || (own == "bool" && name == "int"));
    }
    // An iterator (a generator, or what `iter`, `map`, `filter` and `zip` give): of no builtin
    // class but `object`, and not of an abstract class asking for a method a generator's type
    // lacks, which every other iterator's type lacks too (`Sized`, `Sequence`: `__len__`).
    if matches!(self.load(object), Ty::Iterator(_) | Ty::View(_, crate::ty::ViewOf::Iterator(_))) {
      if let Some(name) = builtin_class
        && BUILTIN_CLASSES.contains(&name)
      {
        return Some(false);
      }
      if let Ty::Stub(stub) = class
        && let Some(Ty::Stub(generator)) = self
          .stdlib
          .class_named("types", "GeneratorType")
          .map(|class| self.stdlib.value(class))
        && self.stdlib.lacks_abstract_of(generator.id, stub.id)
      {
        return Some(false);
      }
      return None;
    }
    // A value of a builtin type: never an instance of a class of the project, and an instance
    // of the builtin classes its type is.
    let builtin: Option<&[&str]> = match self.load(object) {
      Ty::None => Some(&["NoneType"]),
      Ty::Int(_) => Some(&["int"]),
      Ty::Bool(_) => Some(&["bool", "int"]),
      Ty::Float(_) => Some(&["float"]),
      Ty::Str(_) | Ty::StrAround(_) => Some(&["str"]),
      Ty::List(_, _) => Some(&["list"]),
      Ty::Tuple(_) | Ty::TupleOf(_) => Some(&["tuple"]),
      Ty::Dict { .. } => Some(&["dict"]),
      Ty::Set(_) => Some(&["set"]),
      Ty::Function { .. } => Some(&["function"]),
      Ty::Descriptor(DescriptorKind::Property(..), _) => Some(&["property"]),
      Ty::Descriptor(DescriptorKind::Static, _) => Some(&["staticmethod"]),
      Ty::Descriptor(DescriptorKind::Class, _) => Some(&["classmethod"]),
      Ty::BoundMethod { .. } => Some(&["method"]),
      _ => None,
    };
    if let Some(builtin) = builtin {
      if let Some(name) = builtin_class
        && (BUILTIN_CLASSES.contains(&name)
          || matches!(name, "property" | "staticmethod" | "classmethod"))
      {
        return Some(builtin.contains(&name));
      }
      return match (class, &module.exprs[class_expr]) {
        // `None`, which no abstract class registers, as below, nor does one the project derives
        // from those claim it.
        (Ty::Class { id, .. }, _) if builtin == ["NoneType"] && self.checks_as_abstract_only(*id) => Some(false),
        (Ty::Class { id, .. }, _) => (!self.classes[*id].checks_instances).then_some(false),
        // A class of `types`: what the interpreter makes functions, generators and modules
        // of. None is a base of a builtin type, nor an abstract class others register with.
        (Ty::Stub(stub), _) => match &*self.stdlib.get(stub.id) {
          StubItem::Class { source, name, .. } if source == "types" => {
            let name = name.rsplit('.').next().unwrap_or(name);
            Some(builtin.contains(&name))
          }
          // A class the builtin type's stub inherits from (`dict` from `Mapping`). One it does
          // not may still claim it, by registration or by what it defines.
          _ if builtin.iter().any(|name| {
            let Some(Ty::Stub(own)) = self
              .stdlib
              .class_named("builtins", name)
              .map(|class| self.stdlib.value(class))
            else {
              return false;
            };
            self.stdlib.inherits(own.id, stub.id)
          }) =>
          {
            Some(true)
          }
          // `None`, whose class no abstract class registers: one of those only if its class
          // has every method the abstract class asks for (`collections.Iterator`, which
          // asks for `__next__`, is not one).
          _ if builtin == ["NoneType"]
            && let Some(Ty::Stub(none)) = self
              .stdlib
              .class_named("types", "NoneType")
              .map(|class| self.stdlib.value(class))
            && self.stdlib.lacks_abstract_of(none.id, stub.id) =>
          {
            Some(false)
          }
          _ => None,
        },
        _ => None,
      };
    }
    let made_as = self.class_of(object)?;
    // A class that says it is another (`__class__ = dict`, a proxy's `__class__` property):
    // `isinstance` believes it.
    if self.class_attribute(made_as, "__class__").is_some() {
      return None;
    }
    // Inheriting from `dict`: an instance of it, and of what its stub inherits from.
    if self.classes[made_as].holds_dict {
      if builtin_class == Some("dict") {
        return Some(true);
      }
      if let Ty::Stub(stub) = class
        && let Some(Ty::Stub(own)) = self
          .stdlib
          .class_named("builtins", "dict")
          .map(|dict| self.stdlib.value(dict))
        && self.stdlib.inherits(own.id, stub.id)
      {
        return Some(true);
      }
    }
    let inherits_outside = self.classes[made_as]
      .mro
      .iter()
      .any(|base| self.classes[*base].outside);
    let only_the_projects = !inherits_outside && !self.is_opaque(made_as);
    match class {
      Ty::Class { id, .. } => self.is_instance_of(made_as, *id),
      // A class of the library, by the bases the class statements list. One declared to be of
      // the class may be of a subclass, which inherits from more.
      Ty::Stub(stub)
        if let Some(inherits) = self.inherits_library(made_as, stub.id)
          && (inherits || !self.scope.heap.is_declared(object)) =>
      {
        Some(inherits)
      }
      // A class of the library held as one of the project's (`threading.local`), or one it
      // inherits from.
      Ty::Stub(stub)
        if self
          .library_classes_inherited(made_as)
          .iter()
          .any(|own| *own == stub.id || self.stdlib.inherits(*own, stub.id)) =>
      {
        Some(true)
      }
      // A class of `types`, which is no base of a class built only from the project's.
      Ty::Stub(stub) if matches!(&*self.stdlib.get(stub.id), StubItem::Class { source, .. } if source == "types") => {
        only_the_projects.then_some(false)
      }
      // A builtin class, under its own name or held as a value.
      _ if builtin_class.is_some_and(|name| BUILTIN_CLASSES.contains(&name)) => {
        only_the_projects.then_some(false)
      }
      _ => None,
    }
  }
}

/// The items of the tuple written where `module` binds `name`, when that is the only place it
/// does: a statement at its top level, with no function binding the name for itself.
impl TyCheck<'_> {
  /// Whether `expr` is a list, set or dict written out with an element: it holds one.
  fn written_with_element(&self, expr: ExprId) -> bool {
    match &self.module.exprs[expr] {
      Expr::List(items) | Expr::Set(items) => !items.is_empty(),
      Expr::Dict(items) => !items.is_empty(),
      _ => false,
    }
  }
}

/// The answer for each of several values, when it is the same for all of them.
pub(super) fn same_for_each(answers: impl Iterator<Item = Option<bool>>) -> Option<bool> {
  let mut seen = None;
  for answer in answers {
    let answer = answer?;
    if seen.is_some_and(|seen| seen != answer) {
      return None;
    }
    seen = Some(answer);
  }
  seen
}

fn module_tuple<'m>(module: &'m hir::Module, name: &str) -> Option<&'m [ExprId]> {
  if module.rebound_names.iter().any(|n| n == name)
    || module.nested_bound_names.iter().any(|n| n == name)
  {
    return None;
  }
  module.body.iter().find_map(|stmt| match stmt {
    hir::Stmt::Assign {
      target: hir::AssignTarget::Name(target),
      value,
      augmented: false,
      ..
    } if target == name => match &module.exprs[*value] {
      Expr::Tuple(items) => Some(items.as_slice()),
      _ => None,
    },
    _ => None,
  })
}

/// Whether a collection holding `held` is known to be empty.
pub(super) fn known_empty(held: &Ty) -> bool {
  held.holds_nothing()
}

/// The strings `ty` may be, when each is known: a literal, or a union of literals.
pub(super) fn literal_strs(ty: &Ty) -> Option<Vec<String>> {
  match ty {
    Ty::Str(Some(value)) => Some(vec![value.to_string()]),
    Ty::Union(members) => members
      .iter()
      .map(|member| match member {
        Ty::Str(Some(value)) => Some(value.to_string()),
        _ => None,
      })
      .collect(),
    _ => None,
  }
}

/// The iterator that goes through `sources` (see [`TyCheck::iterator_source`]) as `of` says:
/// one that reads them when gone through, where one is an object that may change; otherwise
/// what it gives, which nothing changes.
pub(super) fn iterator_over(sources: Vec<(Ty, bool)>, of: crate::ty::IterOf) -> Ty {
  let live = sources.iter().any(|(_, live)| *live);
  let mut sources: Vec<Ty> = sources.into_iter().map(|(source, _)| source).collect();
  let source = match (of, sources.len()) {
    (crate::ty::IterOf::Elements | crate::ty::IterOf::Enumerated, 1) => sources.remove(0),
    _ => Ty::Tuple(sources),
  };
  match live {
    true => Ty::View(Box::new(source), crate::ty::ViewOf::Iterator(of)),
    false => Ty::Iterator(Box::new(of.items(&source, &|one: &Ty| one.clone()))),
  }
}
