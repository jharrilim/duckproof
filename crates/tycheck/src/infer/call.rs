//! Calls: matching arguments to parameters, checking them against the callee's duck constraints,
//! then re-evaluating its body with the argument types.

use diagnostics::{Diagnostic, TextRange};
use hir::{Expr, ExprId, ParamKind, Stmt};
use indexmap::IndexMap;

use super::{CALL_BUDGET, FnCtx, METACLASS_BUDGET, TyCheck};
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

/// Builtins that iterate over their only argument.
const ITERATING_BUILTINS: &[&str] = &[
  "all",
  "any",
  "enumerate",
  "frozenset",
  "iter",
  "list",
  "max",
  "min",
  "set",
  "sorted",
  "sum",
  "tuple",
];

/// Builtins that neither change the objects passed to them nor hand them back (beyond calling
/// dunders such as `__len__` or `__str__`, which are assumed not to). A builtin that returns its
/// argument's elements, like `sorted`, is not one of these: its result holds the same objects.
const PURE_BUILTINS: &[&str] = &[
  "abs",
  "all",
  "any",
  "bool",
  "range",
  "slice",
  "memoryview",
  "callable",
  "float",
  "format",
  "hash",
  "hasattr",
  "id",
  "int",
  "isinstance",
  "issubclass",
  "len",
  "print",
  "range",
  "repr",
  "round",
  "str",
  "sum",
  "type",
];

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

/// The builtins among [`PURE_BUILTINS`] that go through what a container holds and run its
/// methods: formatting, adding, testing or hashing each element.
const CONTENT_USING_BUILTINS: &[&str] = &[
  "all", "any", "format", "hash", "print", "repr", "str", "sum",
];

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

/// Whether `namespace`, given to `exec` or `eval` as the globals to run in, may be a module's
/// own: `globals()`, `vars(...)`, `locals()` at module level, or what is read as a `__dict__`,
/// `__globals__` or `f_globals`. A dictionary under any other name is taken to be one of its
/// own (`globals()` already made everything the module holds unknown where it was called).
fn may_be_module_namespace(module: &hir::Module, namespace: ExprId) -> bool {
  match &module.exprs[namespace] {
    Expr::Call { callee, .. } => matches!(
      &module.exprs[*callee],
      Expr::Name(name) if matches!(name.as_str(), "globals" | "vars" | "locals")
    ),
    Expr::Attribute { attr, .. } => {
      matches!(attr.as_str(), "__dict__" | "__globals__" | "f_globals")
    }
    _ => false,
  }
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
  args: &'m [ExprId],
  /// What each argument was where the call is, apart from the store: the method that made
  /// the call is long finished by the time this is checked.
  arg_tys: Vec<Ty>,
  keywords: &'m [(String, ExprId)],
  keyword_tys: Vec<Ty>,
}

/// An argument of a call checked once the module has run that does not provide what the
/// function requires of its parameter.
struct LateProblem {
  arg: ExprId,
  arg_ty: Ty,
  /// Which parameter, counting the function's first.
  param: usize,
  reason: String,
  /// What it rests on, for a warning; an error if nothing.
  note: Option<&'static str>,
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
}

impl Handed {
  fn is_empty(&self) -> bool {
    self.positional.is_empty() && self.keywords.is_empty() && self.maybe_keywords.is_empty()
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
}

/// Said of a revealed type that is what an annotation says rather than what was worked out.
pub const DECLARED_NOTE: &str =
  "declared: taken from a type annotation, which Python does not enforce";

/// What following one of several possible callees costs, in statements.
const UNION_CALLEE_COST: u64 = 50;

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
const MAX_UNION_CALLEES: usize = 8;

impl<'m> TyCheck<'m> {
  pub(super) fn infer_call(
    &mut self,
    call: ExprId,
    callee: ExprId,
    args: &'m [ExprId],
    keywords: &'m [(String, ExprId)],
    handed: Option<(Handed, ExprId)>,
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
        Diagnostic::error(
          "type::failing-call",
          format!("{}: {}", followed.fails, failure.message),
          span,
        )
        .with_label_in(file, failure.span, "raised here")
        .with_note(format!("found by {} ({})", followed.how, failure.code)),
      );
    } else if let Some((module, failure)) = may_fail.into_iter().next() {
      // Fails on some paths through what is called, for these arguments: which paths are taken
      // is not known, so this is not proven.
      let file = (module != self.current).then(|| self.index.paths[module].clone());
      self.report(
        Diagnostic::warning(
          "type::may-fail",
          format!("{}: {}", followed.may_fail, failure.message),
          span,
        )
        .with_label_in(file, failure.span, "raised here, on some paths")
        .with_note(format!(
          "found by {} ({}); whether that path is taken is not known",
          followed.how, failure.code
        )),
      );
    }
  }

  /// `mock.patch("pkg.module.name")`, `patch.object(module, "name")`, `setattr(module,
  /// "name", value)`: what the module has under the name is replaced, for a while at least.
  pub(super) fn note_patch(&mut self, callee: ExprId, args: &[ExprId]) {
    let module = self.module;
    let name = match &module.exprs[callee] {
      Expr::Name(name) => name.as_str(),
      Expr::Attribute { attr, .. } => attr.as_str(),
      _ => return,
    };
    match (name, args) {
      ("patch", [target, ..]) => {
        if let Expr::Str(target) = &module.exprs[*target]
          && let Some((owner, attr)) = target.rsplit_once('.')
        {
          self.note_replaced(owner, attr);
        }
      }
      ("object" | "setattr", [owner, attr, ..]) => {
        if let Expr::Str(attr) = &module.exprs[*attr]
          && let Some(Ty::Module(owner)) = self.peek_name(*owner)
        {
          self.note_replaced(&owner, attr);
        }
      }
      _ => {}
    }
  }

  /// What `expr` holds, if it is a name, without evaluating anything.
  pub(super) fn peek_name(&self, expr: ExprId) -> Option<Ty> {
    match &self.module.exprs[expr] {
      Expr::Name(name) => self.scope.lookup(name).cloned(),
      _ => None,
    }
  }

  fn infer_call_here(
    &mut self,
    call: ExprId,
    callee: ExprId,
    args: &'m [ExprId],
    keywords: &'m [(String, ExprId)],
    handed: Option<(Handed, ExprId)>,
  ) -> Ty {
    let module = self.module;
    // Arguments handed on are followed only into the project's own functions and classes;
    // anywhere else, the call is not modelled. `fallback` is it as it is then. Handing on
    // nothing is the call as it is written out, whatever is called.
    let (handed, fallback) = match handed {
      Some((handed, fallback)) if !handed.is_empty() => (handed, Some(fallback)),
      _ => (Handed::default(), None),
    };
    if let Some(fallback) = fallback {
      let builtin = matches!(&module.exprs[callee], Expr::Name(name)
        if self.scope.lookup(name).is_none()
          && !module.bound_names.contains(name)
          && !module.rebound_names.contains(name));
      if builtin {
        return self.infer_expr(fallback);
      }
    }

    // A builtin, unless the module gives the name another meaning somewhere: that may be
    // what it means by the time this runs.
    if let Expr::Name(name) = &module.exprs[callee]
      && self.scope.lookup(name).is_none()
      && !module.bound_names.contains(name)
      && !module.rebound_names.contains(name)
    {
      match name.as_str() {
        // The class body's names, to be written to under any name.
        "locals" | "vars" if args.is_empty() && self.scope.in_class_body() => {
          if let Some(class) = self.class_stack.last() {
            self.classes[*class].opaque = true;
            self.classes[*class].replaced = true;
            self.classes[*class].changed_in_project = true;
          }
        }
        // The module's names, likewise, or code that may bind any of them.
        "locals" | "vars" if args.is_empty() && self.scope.at_module_level() => {
          self.scope.forget_module();
        }
        "globals" => self.scope.forget_module(),
        // Code run in the module's namespace: it is handed everything the module holds, as
        // code not followed is handed what it is given, and may bind any of its names. Given a
        // namespace of its own, it binds names there: it changes the module no more than any
        // other code that is not followed.
        "exec" | "eval" => {
          let namespace = args.get(1).or_else(|| {
            keywords
              .iter()
              .find(|(k, _)| k == "globals")
              .map(|(_, v)| v)
          });
          if namespace.is_none_or(|namespace| may_be_module_namespace(module, *namespace)) {
            let held: Vec<Ty> = self
              .scope
              .module_variables(self.current)
              .into_values()
              .collect();
            for value in &held {
              self.escape(value);
            }
            self.scope.forget_module();
          }
        }
        _ => {}
      }
      self.constrain_builtin_args(name, args);
      // A generator expression handed to one of these is gone through now.
      if matches!(
        name.as_str(),
        "list" | "tuple" | "set" | "frozenset" | "dict" | "sum" | "sorted" | "min" | "max"
      ) && let [first, ..] = args
      {
        self.consumed_now = Some(*first);
      }
      let outer = std::mem::take(&mut self.consumed_not_iterable);
      let result = if keywords.is_empty() {
        self.infer_builtin_call(name, args)
      } else {
        self.infer_keyed_builtin(name, args, keywords)
      };
      // Handed something it cannot go through, it raises `TypeError`.
      if std::mem::replace(&mut self.consumed_not_iterable, outer) {
        return Ty::Never;
      }
      if let Some(ty) = result {
        // These compare or hash the elements they are given, which the result still holds.
        match name.as_str() {
          "sorted" | "min" | "max" => self.used_through(&ty, super::COMPARING),
          "set" | "frozenset" => self.used_through(&ty, super::HASHING),
          _ => {}
        }
        return ty;
      }
    }

    // `functools.wraps(wrapped)(wrapper)`, as a decorator in a decorator: `wrapper` itself,
    // given `wrapped`'s name, docstring and the like.
    if let Expr::Call {
      callee: maker,
      args: made_from,
      keywords: made_with,
    } = &module.exprs[callee]
      && let ([wrapped], [wrapper], true, true) = (
        made_from.as_slice(),
        args,
        made_with.is_empty(),
        keywords.is_empty() && fallback.is_none(),
      )
      && matches!(self.infer_expr(*maker), Ty::Stub(stub) if &*stub.name == "functools.wraps")
    {
      self.infer_expr(*wrapped);
      return self.infer_expr(*wrapper);
    }

    // `type.__new__(cls, name, bases, namespace)` while a metaclass that is followed makes
    // a class.
    if let Expr::Attribute { object, attr } = &module.exprs[callee]
      && attr == "__new__"
      && !self.making_class.is_empty()
      && let Some(made) = self.type_new(*object, args)
    {
      return made;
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

    // For `receiver.method(...)`, look at the receiver before deciding what the method is.
    let mut receiver = None;
    let callee_ty = match &module.exprs[callee] {
      Expr::Attribute { object, attr } => {
        let object_ty = match attr.as_str() {
          "items" | "keys" | "values" | "get" | "copy" => self.read_only(*object),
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
        if let Some(fallback) = fallback
          && (object_ty.is_collection() || matches!(object_ty, Ty::Tuple(_)))
        {
          return self.infer_expr(fallback);
        }
        // A string written out, in other case or without the space around it.
        if let (Ty::Str(Some(text)), [], []) = (&object_ty, args, keywords) {
          let changed = match attr.as_str() {
            "lower" => Some(text.to_lowercase()),
            "upper" => Some(text.to_uppercase()),
            "strip" => Some(text.trim().to_string()),
            "lstrip" => Some(text.trim_start().to_string()),
            "rstrip" => Some(text.trim_end().to_string()),
            _ => None,
          };
          if let Some(changed) = changed {
            return Ty::Str(Some(changed));
          }
        }
        // Whether a string written out begins or ends with another.
        if let (Ty::Str(Some(text)), "startswith" | "endswith", [arg], []) =
          (&object_ty, attr.as_str(), args, keywords)
          && let Ty::Str(Some(part)) = self.infer_expr(*arg)
        {
          return Ty::Bool(Some(match attr.as_str() {
            "startswith" => text.starts_with(part.as_str()),
            _ => text.ends_with(part.as_str()),
          }));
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
          let method = if keywords.is_empty() || sorting {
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
            } else if !sorting {
              self.escape(ty);
            }
          }
          let span = self.module.span(callee);
          if self.report_stub_lacks(&object_ty, attr, span) {
            self.escape(&object_ty);
            return Ty::External;
          }
          return self
            .infer_collection_method(*object, &object_ty, method, &arg_tys)
            .unwrap_or(Ty::External);
        }
        let ty = self.infer_attribute(callee, *object, &object_ty, attr);
        receiver = Some((*object, object_ty));
        ty
      }
      _ => self.infer_expr(callee),
    };
    let callee_relied = self.relied_on_declared.get();
    if let Some(fallback) = fallback
      && !self.follows_handed(&callee_ty)
    {
      return self.infer_expr(fallback);
    }
    let handing_on = fallback.is_some();

    let call_args = CallArgs {
      call,
      args,
      arg_tys: args.iter().map(|arg| self.infer_expr(*arg)).collect(),
      keywords,
      keyword_tys: keywords
        .iter()
        .map(|(_, keyword)| self.infer_expr(*keyword))
        .collect(),
      handed,
    };
    self.callee_relied = callee_relied;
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
        keywords: keywords.iter().map(|(name, _)| name.clone()).collect(),
        ret: Box::new(Ty::External),
      };
      self.scope.constrain_param_as(name, attr, shape);
    }
    // `self.method(...)` in a method, or in a function or lambda nested in one: the object is
    // an instance of the class, so the method is the class's. Which one that is, is known once
    // the class body is complete.
    if let Some((name, attr)) = called
      && attr != CALL
      && !handing_on
      && self.call_depth == 0
      && self.quiet == 0
      && let Some((method, class)) = self.method_of_self(name)
    {
      self.self_calls.push(SelfCall {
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
      });
    }

    // A parameter of ours handed to code that may set attributes on it: what we read from it
    // afterwards is not something our caller has to provide.
    let pure = matches!(
      &module.exprs[callee],
      Expr::Name(name) if PURE_BUILTINS.contains(&name.as_str()) && self.scope.lookup(name).is_none()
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

    // `super().__init__()` reaching `object`'s, which does nothing. With arguments, Python 3
    // raises and Python 2 only warns: that is left as a call not followed.
    if let Expr::Attribute { attr, .. } = &module.exprs[callee]
      && let Some((_, Ty::Super { class, receiver })) = &receiver
      && call_args.is_empty()
      && self.reaches_object(*class, receiver, attr)
    {
      return Ty::None;
    }

    // Calling itself in its own body: checked once the body is, as it was before its name was
    // bound there.
    let callee_ty = match self.calls_itself(&callee_ty) {
      true => Ty::External,
      false => callee_ty,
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
    self.dispatch_call(callee, callee_ty, &receiver, pure, &call_args)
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
  fn dispatch_call(
    &mut self,
    callee: ExprId,
    callee_ty: Ty,
    receiver: &Option<(ExprId, Ty)>,
    pure: bool,
    call_args: &CallArgs<'_>,
  ) -> Ty {
    let module = self.module;
    match callee_ty {
      Ty::Function { id, params, ret } => {
        let name = self.def(id).name.clone();
        match self.call_function(&name, id, &params, None, call_args) {
          Ok((ret, _)) => ret,
          Err(skipped) => {
            if skipped != Skipped::Rejected {
              self.unevaluated(id, skipped);
              self.escape_args(call_args);
            }
            self.unfollowed_result(id, &ret)
          }
        }
      }
      Ty::Stub(stub) => self.call_stub(&stub, call_args),
      // What the method does to the instance is seen by everything that refers to it.
      Ty::BoundMethod {
        receiver: self_ty,
        function,
      } => {
        let Ty::Function { id, params, ret } = *function else {
          return Ty::External;
        };
        // A declared object may be of a subclass, whose method is another. The arguments
        // are checked against this one, as a warning; what it does is not taken to happen.
        if self.scope.heap.is_declared(&self_ty) {
          self.relied_on_declared.set(true);
          let name = self.def(id).name.clone();
          self.bind_args(&name, id, 1, call_args);
          self.run_unseen(id);
          self.escape_args(call_args);
          return self.unfollowed_result(id, &Ty::External);
        }
        let def = self.def(id);
        match self.call_function(&def.name, id, &params, Some(*self_ty), call_args) {
          Ok((ret, _)) => ret,
          Err(skipped) => {
            if skipped != Skipped::Rejected {
              self.unevaluated(id, skipped);
              self.escape_args(call_args);
              if let Some((receiver, receiver_ty)) = receiver {
                self.escape_expr(*receiver, receiver_ty);
              }
            }
            self.unfollowed_result(id, &ret)
          }
        }
      }
      Ty::Class { id, name } => self.instantiate(id, name, call_args),
      // An instance is called through its class's `__call__`.
      Ty::Ref(_) if self.is_callable(&callee_ty) == Some(true) => {
        match self.lookup_attribute(&callee_ty, CALL) {
          Some(method @ Ty::BoundMethod { .. }) => {
            let called_on = Some((callee, callee_ty));
            self.dispatch_call(callee, method, &called_on, pure, call_args)
          }
          // Something other than a plain method under that name.
          _ => {
            self.escape_args(call_args);
            self.escape_expr(callee, &callee_ty);
            Ty::External
          }
        }
      }
      // It may be any of several things. Each is called from the state as it is now, and what
      // each leaves behind is joined; an error only some of them would give is not reported.
      // Too many to follow each: it is a call to something unknown.
      Ty::Union(members) if members.len() > MAX_UNION_CALLEES => {
        self.escape_args(call_args);
        if let Some((receiver, receiver_ty)) = receiver {
          self.escape_expr(*receiver, receiver_ty);
        }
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
        let members = self.merge_shared_methods(members);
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
          let returned = match member {
            Callee::One(member) => self.dispatch_call(callee, member, receiver, pure, call_args),
            Callee::Together(classes, init) => {
              self.instantiate_together(&classes, &init, call_args)
            }
          };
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
            "type::not-callable",
            format!("`{}` is not callable", self.show(&callee_ty)),
            module.span(callee),
          );
          return Ty::Error;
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
                // A tuple's hash is made from those of what it holds.
                self.contents_used_through(&ty, super::HASHING);
              } else if CONTENT_USING_BUILTINS.contains(&builtin.as_str()) {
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
          self.escape_args(call_args);
          // A value set on the object itself is not handed the object when called, as a
          // method of its class is. Nor can it hold the object already: code not followed
          // that had it would have made the object unknown.
          let own_value = match (&module.exprs[callee], receiver) {
            (Expr::Attribute { attr, .. }, Some((_, receiver_ty))) => matches!(
              self.load(receiver_ty),
              Ty::Instance { attrs, .. } if attrs.contains_key(attr)
            ),
            _ => false,
          };
          if let Some((receiver, receiver_ty)) = receiver
            && !own_value
          {
            self.escape_expr(*receiver, receiver_ty);
          }
        }
        Ty::External
      }
    }
  }

  /// Runs the method that builtin `builtin` calls implicitly on `object`, for what it does;
  /// what it returned, if the class defines one.
  fn touch_dunders(&mut self, builtin: &str, object: &Ty) -> Option<Ty> {
    // In order of preference: the first one the class defines is the one that is called.
    let candidates: &[&str] = match builtin {
      "print" | "str" => &["__str__", "__repr__"],
      "format" => &["__format__", "__str__", "__repr__"],
      "range" => &["__index__"],
      "repr" => &["__repr__"],
      "bool" => &["__bool__", "__len__"],
      "abs" => &["__abs__"],
      "int" => &["__int__", "__index__"],
      "float" => &["__float__", "__index__"],
      "hash" => &["__hash__"],
      "round" => &["__round__"],
      "any" | "all" | "sum" => &["__iter__"],
      _ => &[],
    };
    candidates
      .iter()
      .find_map(|dunder| self.call_dunder(object, dunder, Vec::new()))
  }

  /// `super(class, receiver)`: of an object that may be any of several, one for each of
  /// them. Of one whose class is not known, nothing known, and the object is handed to
  /// whatever runs.
  fn super_of(&mut self, class: ClassId, receiver: Ty) -> Ty {
    let members = match &receiver {
      Ty::Union(members) => members.clone(),
      receiver => vec![receiver.clone()],
    };
    if members.iter().all(|member| self.class_of(member).is_some()) {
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
        _ => Ty::Union(supers),
      };
    }
    self.escape(&receiver);
    Ty::External
  }

  /// Of what a call may be calling, the methods that objects which are alternatives to each
  /// other (see [`TyCheck::alternatives_of`]) each have from the same definition, as one
  /// method of whichever of them it is: it runs once, and what it does to the object is done
  /// to whichever that is.
  fn merge_shared_methods(&self, members: Vec<Ty>) -> Vec<Ty> {
    let mut merged: Vec<Ty> = Vec::new();
    // For each method made of several: where it is, and its objects.
    let mut groups: Vec<(usize, FuncId, crate::ty::ObjId, Vec<Ty>)> = Vec::new();
    for member in members {
      if let Ty::BoundMethod { receiver, function } = &member
        && let (Ty::Ref(object), Ty::Function { id, .. }) = (&**receiver, &**function)
        && let Some(&group) = self.alternatives.get(&object.id)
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
          if self.alternatives_of(objects).is_some() {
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
        Some(classes) => classes.push((*id, name.clone())),
        None => out.push(Callee::Together(vec![(*id, name.clone())], init)),
      }
    }
    // One alone is made as any class is.
    out
      .into_iter()
      .map(|callee| match callee {
        Callee::Together(mut classes, _) if classes.len() == 1 => {
          let (id, name) = classes.pop().unwrap();
          Callee::One(Ty::Class { id, name })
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
          name: name.clone(),
          attrs: IndexMap::new(),
          partial: false,
        })
      })
      .collect();
    let group = instances
      .iter()
      .filter_map(Ty::object_ref)
      .map(|object| object.id)
      .collect::<Vec<_>>();
    for object in &group {
      self.alternatives.insert(*object, group[0]);
    }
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
      (Ok((_, mut frame)), Some(self_param)) => match frame.vars.swap_remove(&self_param) {
        Some(after) if after == made => after,
        _ => Ty::External,
      },
      (Err(skipped), _) => {
        if skipped != Skipped::Rejected {
          self.unevaluated(id, skipped);
          self.escape_args(call);
        }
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
        Ty::Union(objects) => objects.clone(),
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
    self.alternatives_of(&all)?;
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
    let group = objects[0];
    for object in objects {
      self.alternatives.insert(object, group);
    }
  }

  /// `issubclass(object, class)`, when it is certain: `object` is one of the project's classes
  /// (or each of several gives the same answer), and `class` one of them or a tuple of them.
  fn subclass_of(&self, object: &Ty, class: &Ty) -> Option<bool> {
    if self.scope.heap.is_declared(object) {
      return None;
    }
    if let Ty::Union(members) = object {
      return same_for_each(members.iter().map(|member| self.subclass_of(member, class)));
    }
    match (object, class) {
      (_, Ty::Tuple(classes)) => {
        let each: Vec<Option<bool>> = classes
          .iter()
          .map(|class| self.subclass_of(object, class))
          .collect();
        if each.contains(&Some(true)) {
          Some(true)
        } else if each.iter().all(|known| *known == Some(false)) {
          Some(false)
        } else {
          None
        }
      }
      (Ty::Class { id: object, .. }, Ty::Class { id: class, .. }) => {
        self.is_instance_of(*object, *class)
      }
      _ => None,
    }
  }

  /// What `int(value)`, `float(value)`, `bool(value)`, `str(value)` or `repr(value)` gives,
  /// as the language declares it: always an `int`, `float` or `bool`; a `str` for `str` and
  /// `repr`, or whatever its own `__str__` or `__repr__` gives for an object of the project's
  /// (which may be of a subclass of `str`). A value written out is converted as Python would.
  fn convert(&mut self, builtin: &str, value: &Ty) -> Ty {
    let given = self.load(value);
    let given = given.undeclared().0.clone();
    let from_dunder = if value.instance_class().is_some() {
      self.touch_dunders(builtin, value)
    } else {
      if CONTENT_USING_BUILTINS.contains(&builtin) {
        self.contents_used_through(value, super::SHOWING);
      }
      None
    };
    match builtin {
      "int" => Ty::Int(match given {
        Ty::Int(known) => known,
        Ty::Bool(known) => known.map(i64::from),
        Ty::Float(Some(known)) if known.is_finite() && known.abs() < 9.0e18 => {
          Some(known.trunc() as i64)
        }
        Ty::Str(Some(text)) if !text.contains('_') => text.trim().parse().ok(),
        _ => None,
      }),
      "float" => Ty::Float(match given {
        Ty::Float(known) => known,
        Ty::Int(known) => known.map(|known| known as f64),
        Ty::Bool(known) => known.map(|known| f64::from(u8::from(known))),
        _ => None,
      }),
      "bool" => match from_dunder {
        // Its `__bool__` or `__len__` ran above: what it said is the value.
        Some(Ty::Bool(known)) => Ty::Bool(known),
        Some(Ty::Int(known)) => Ty::Bool(known.map(|length| length != 0)),
        Some(_) => Ty::Bool(None),
        None => Ty::Bool(self.truthiness_of(value)),
      },
      _ => match given {
        Ty::Str(Some(text)) if builtin == "str" => Ty::Str(Some(text)),
        Ty::Int(Some(known)) => Ty::Str(Some(known.to_string())),
        Ty::Bool(Some(known)) => Ty::Str(Some(if known { "True" } else { "False" }.into())),
        Ty::None => Ty::Str(Some("None".into())),
        // Its own method decides: a `str` it gives is the value.
        _ if value.instance_class().is_some() => match from_dunder {
          Some(returned) if matches!(returned, Ty::Str(_)) => returned,
          Some(_) => Ty::External,
          // Not one it defines: `object`'s, which gives a `str`.
          None
            if self
              .class_of(value)
              .is_some_and(|class| !self.classes[class].outside) =>
          {
            Ty::Str(None)
          }
          None => Ty::External,
        },
        Ty::Int(_)
        | Ty::Bool(_)
        | Ty::Float(_)
        | Ty::Str(_)
        | Ty::List(..)
        | Ty::Tuple(_)
        | Ty::Dict { .. }
        | Ty::Set(..)
        | Ty::Function { .. }
        | Ty::Class { .. } => Ty::Str(None),
        // An object that may have a `__str__` of its own, which may give a subclass of `str`:
        // a `str`, as declared.
        _ => self.declared_value(&Ty::Str(None)),
      },
    }
  }

  /// What a call of function `id` gives when its body was not followed: what it is declared
  /// to return, taken on trust, or else what its definition was inferred to (`inferred`).
  fn unfollowed_result(&mut self, id: FuncId, inferred: &Ty) -> Ty {
    let def = self.def(id);
    if def.is_generator {
      // What it was worked out to give for these arguments, or else for any. The generator
      // holds the objects it gives, and may give one again after changing it.
      let generated = self
        .generated
        .take()
        .map(|elements| Ty::Iterable(Box::new(elements)));
      let known =
        generated.or_else(|| matches!(inferred, Ty::Iterable(_)).then(|| inferred.clone()));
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
      let applies = !def.is_deferred || matches!(declared, Ty::Iterable(_));
      if applies && declared != Ty::External {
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
    match skipped {
      Skipped::Rejected => {}
      // It has run, or is running: whatever it can reach may have changed.
      Skipped::NotRun => self.run_unseen(id),
      // It may run at any time from now on.
      Skipped::Deferred => self.release_function(id),
      // What it does is not in the project to be followed; the caller forgets what it was
      // given.
      Skipped::Declared => {}
    }
  }

  /// The call was not evaluated, so what it does to its arguments is not known.
  fn escape_args(&mut self, call: &CallArgs<'_>) {
    let positional = call.positional();
    let keywords = call.keyword_args().map(|(_, arg, ty)| (arg, ty));
    let maybe = call
      .handed
      .maybe_keywords
      .iter()
      .map(|(_, ty)| (call.call, ty));
    let all: Vec<(ExprId, Ty)> = positional
      .chain(keywords)
      .chain(maybe)
      .map(|(arg, ty)| (arg, ty.clone()))
      .collect();
    for (arg, ty) in all {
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

  /// `sorted`, `min` and `max` with `key=`, `reverse=` or `default=`.
  fn infer_keyed_builtin(
    &mut self,
    name: &str,
    args: &[ExprId],
    keywords: &[(String, ExprId)],
  ) -> Option<Ty> {
    let known = |keyword: &str| matches!(keyword, "key" | "reverse" | "default");
    let [iterable] = args else {
      return None;
    };
    if !matches!(name, "sorted" | "min" | "max") || !keywords.iter().all(|(k, _)| known(k)) {
      return None;
    }
    let consumed = self.consume_iterable_or_empty(*iterable);
    let elements = consumed.clone().unwrap_or(Ty::Never);
    // Nothing to sort is an empty list; `min` and `max` of nothing raise, or give the default.
    let mut result = match (consumed, name) {
      (None, "sorted") => Ty::Never,
      (consumed, _) => consumed.unwrap_or(Ty::External),
    };
    for (keyword, value) in keywords {
      let value = self.infer_expr(*value);
      match keyword.as_str() {
        "key" => self.call_key(&value, elements.clone()),
        "default" => result = Ty::union([result, value]),
        _ => {}
      }
    }
    Some(match name {
      "sorted" => self.alloc(Ty::List(Box::new(result), None)),
      _ => result,
    })
  }

  /// Calls `key` with each of `elements`, as `sorted(..., key=key)` does: not at all when there
  /// are none, which is not known unless the collection is known to be empty.
  fn call_key(&mut self, key: &Ty, elements: Ty) {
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
  fn call_with(&mut self, callee: &Ty, args: Vec<Ty>) -> Ty {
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
      _ => {
        self.escape(callee);
        for arg in &args {
          self.escape(arg);
        }
        Ty::External
      }
    }
  }

  /// The type of the elements of the iterable `iterable`, for a builtin that goes through them.
  /// For anything but the collections we model, iterating runs code we do not follow, so the
  /// object is forgotten and its elements are unknown.
  fn consume_iterable(&mut self, iterable: ExprId) -> Ty {
    let ty = self.read_only(iterable);
    let held = self.load(&ty);
    self.elements_consumed(iterable, &ty, held)
  }

  /// What [`Self::consume_iterable`] gives, or `None` when the iterable is known to be empty.
  fn consume_iterable_or_empty(&mut self, iterable: ExprId) -> Option<Ty> {
    let ty = self.read_only(iterable);
    let held = self.load(&ty);
    if known_empty(&held) {
      return None;
    }
    Some(self.elements_consumed(iterable, &ty, held))
  }

  fn elements_consumed(&mut self, iterable: ExprId, ty: &Ty, held: Ty) -> Ty {
    match held {
      Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::Str(_)
      | Ty::Iterable(_) => held.iter_element(),
      // What the stub of its class says iterating over it gives.
      Ty::StubInstance(stub, arguments) => self.stub_elements(&stub, &arguments, 0).declared_deep(),
      _ if self.is_iterable(ty) == Some(false) => {
        let message = format!("`{}` is not iterable", self.show(ty));
        self.error("type::not-iterable", message, self.module.span(iterable));
        self.consumed_not_iterable = true;
        Ty::Never
      }
      // An object of the project's is gone through with its own methods, as a loop does.
      _ => self.elements_through_methods(ty).unwrap_or_else(|| {
        self.escape_expr(iterable, ty);
        Ty::External
      }),
    }
  }

  /// What builtin `name` requires of the parameters passed to it: the ones it iterates over
  /// must be iterable, and the function `map` is given must take one argument per iterable.
  fn constrain_builtin_args(&mut self, name: &str, args: &[ExprId]) {
    let module = self.module;
    if let ("len", [sized]) = (name, args) {
      self.require_dunder(*sized, "__len__");
    }
    let iterated: &[ExprId] = match (name, args) {
      ("zip", args) => args,
      ("map", [function, iterables @ ..]) => {
        if let Expr::Name(function) = &module.exprs[*function] {
          let shape = Ty::Callable {
            params: Some(vec![Ty::External; iterables.len()]),
            keywords: Vec::new(),
            ret: Box::new(Ty::External),
          };
          self.scope.constrain_param_as(function, CALL, shape);
        }
        iterables
      }
      // `filter(None, items)` is allowed, so nothing is required of its first argument.
      ("filter", [_, iterable]) => std::slice::from_ref(iterable),
      // With several arguments, `min` and `max` compare the arguments themselves.
      (name, [iterable]) if ITERATING_BUILTINS.contains(&name) => std::slice::from_ref(iterable),
      ("enumerate" | "sorted" | "sum", [iterable, ..]) => std::slice::from_ref(iterable),
      _ => &[],
    };
    for arg in iterated {
      if let Expr::Name(parameter) = &module.exprs[*arg] {
        self
          .scope
          .constrain_param_elements(parameter, &Ty::External);
      }
    }
  }

  /// The few builtins the checker understands. `None` when `name(args)` is not one of them.
  fn infer_builtin_call(&mut self, name: &str, args: &[ExprId]) -> Option<Ty> {
    let module = self.module;
    match (name, args) {
      // `reveal_type(expr)` reports the inferred type, as in other Python type checkers.
      ("reveal_type", [arg]) => {
        let ty = self.infer_expr(*arg);
        let mut revealed = Diagnostic::information(
          "reveal::type",
          format!("revealed type: `{}`", self.show(&ty)),
          module.span(*arg),
        );
        if self.scope.heap.rests_on_declared(&ty) {
          revealed = revealed.with_note(DECLARED_NOTE);
        }
        self.report(revealed);
        Some(ty)
      }
      // `setattr(object, "name", value)` is `object.name = value`.
      ("setattr", [object, attr, value]) if matches!(&module.exprs[*attr], Expr::Str(_)) => {
        let Expr::Str(attr) = &module.exprs[*attr] else {
          return None;
        };
        let value = self.infer_expr(*value);
        self.assign_attribute(*object, attr, value);
        Some(Ty::None)
      }
      // `any(test(item) for item in items)` over a tuple whose items are known.
      ("any" | "all", [iterable]) => self.any_of_tuple(name == "any", *iterable),
      // `setattr(cls, name, value)`, under a name not written out.
      ("setattr", [object, attr, value])
        if self
          .peek_name(*object)
          .is_some_and(|held| self.set_by_name_followed(&held)) =>
      {
        self.setattr_by_name(*object, *attr, *value)
      }
      ("hasattr", [object, attr]) => {
        let object_ty = self.infer_expr(*object);
        self.infer_expr(*attr);
        let known = match &module.exprs[*attr] {
          // A property is asked by running its getter, which may raise `AttributeError`.
          Expr::Str(attr) => match self.property_getter(&object_ty, attr) {
            Some(getter) => {
              self.read_property(&object_ty, &getter);
              None
            }
            None => self.has_attribute(&object_ty, attr),
          },
          _ => None,
        };
        // Asking is reading: it runs the hooks a read would.
        self.used_through(&object_ty, &["__getattr__", "__getattribute__"]);
        Some(Ty::Bool(known))
      }
      ("isinstance", [object, class]) => {
        let object_ty = self.infer_expr(*object);
        let class_ty = self.infer_expr(*class);
        // What a declared object is an instance of is taken on trust, not known.
        let known = if self.scope.heap.is_declared(&object_ty) {
          None
        } else {
          self.instance_of(&object_ty, *class, &class_ty)
        };
        Some(Ty::Bool(known))
      }
      // `type(name, bases, namespace)` makes a class: a subclass of each base that the
      // checker never sees.
      ("type", [name, bases, namespace])
        if let Some(made) = self.make_type(*name, *bases, *namespace) =>
      {
        Some(made)
      }
      ("type", [_, _, _]) => {
        for arg in args {
          let ty = self.infer_expr(*arg);
          match &ty {
            Ty::Tuple(bases) => {
              for base in bases {
                self.escape(base);
                // Its subclass has what the namespace holds: not a rare change.
                if let Ty::Class { id, .. } = base {
                  self.classes[*id].replaced = true;
                }
              }
            }
            other => self.escape(other),
          }
        }
        Some(Ty::External)
      }
      ("type", [object]) => {
        let object_ty = self.infer_expr(*object);
        Some(match self.load(&object_ty) {
          Ty::Instance { class, name, .. } => Ty::Class { id: class, name },
          // A class its metaclass of the project made, and is known to have.
          Ty::Class { id, .. } if !self.classes[id].outside => match self.classes[id].metaclass {
            Some(metaclass) => Ty::Class {
              id: metaclass,
              name: self.class_name(metaclass),
            },
            None => Ty::External,
          },
          _ => Ty::External,
        })
      }
      // `getattr(object, name)`, where `name` holds one of a few names known: each is read.
      // Not a class, which the next case is for.
      ("getattr", [object, name])
        if let Expr::Name(variable) = &module.exprs[*name]
          && let Some(names) = self.scope.lookup(variable).and_then(literal_strs)
          && !matches!(
            &module.exprs[*object],
            Expr::Name(held) if matches!(self.scope.lookup(held), Some(Ty::Class { .. }))
          ) =>
      {
        let object_ty = self.infer_expr(*object);
        self.infer_expr(*name);
        let read: Vec<Ty> = names
          .iter()
          .map(|attr| self.read_named(*object, &object_ty, attr))
          .collect();
        Some(Ty::union(read))
      }
      // `getattr(Class, name)`, the name not written out: some attribute of the class. Reading
      // it does not change the class, but what it gives may be used anywhere: a method may be
      // called, and an object changed.
      ("getattr", [object, name])
        if !matches!(&module.exprs[*name], Expr::Str(_))
          && matches!(&module.exprs[*object], Expr::Name(_)) =>
      {
        let object_ty = self.infer_expr(*object);
        let Ty::Class { id, .. } = self.load(&object_ty) else {
          return None;
        };
        let info = &self.classes[id];
        if info.construction_unknown || info.reads_hooked {
          return None;
        }
        let held: Vec<Ty> = info
          .mro
          .iter()
          .flat_map(|class| self.classes[*class].attrs.values())
          .cloned()
          .collect();
        self.infer_expr(*name);
        for ty in held {
          match &ty {
            Ty::Function { .. } | Ty::Descriptor(..) => {
              let mut functions = Vec::new();
              ty.functions(&mut functions);
              for function in functions {
                self.release_function(function);
              }
            }
            // A class read out is not changed by being read: its methods may be called, as
            // it may be, from now on.
            Ty::Class { id, .. } => {
              for method in self.methods_of(*id) {
                self.release_function(method);
              }
            }
            _ => self.escape(&ty),
          }
        }
        Some(Ty::External)
      }
      ("getattr", [object, attr]) => {
        let Expr::Str(attr) = &module.exprs[*attr] else {
          return None;
        };
        let object_ty = self.infer_expr(*object);
        Some(self.read_named(*object, &object_ty, attr))
      }
      // `getattr(object, "attr", default)`: what `object.attr` reads if the object has it, the
      // default if it certainly does not, and either when that is not known. A property's
      // getter may raise `AttributeError`, which gives the default too. Before, the object was
      // handed to code not followed, and forgotten with all it held: peewee's `WrappedNode`
      // asks a column so for `_coerce`, and lost its table on every `desc()`.
      ("getattr", [object, attr, default]) if matches!(&module.exprs[*attr], Expr::Str(_)) => {
        let Expr::Str(attr) = &module.exprs[*attr] else {
          return None;
        };
        let object_ty = self.infer_expr(*object);
        let default_ty = self.infer_expr(*default);
        // Each of several objects is asked on its own (`getattr(meta, "database", None)`,
        // where `meta` is a class or `None`).
        let members = match &object_ty {
          Ty::Union(members) => members.clone(),
          object_ty => vec![object_ty.clone()],
        };
        let mut found = Vec::new();
        for member in &members {
          let has = if self.property_getter(member, attr).is_some() {
            None
          } else {
            self.has_attribute(member, attr)
          };
          found.push(match has {
            Some(true) => self.read_named(*object, member, attr),
            Some(false) => {
              // Asking is reading: it runs the hooks a read would.
              self.used_through(member, &["__getattr__", "__getattribute__"]);
              default_ty.clone()
            }
            None => {
              let read = self.read_named(*object, member, attr);
              read.join(&default_ty)
            }
          });
        }
        Some(Ty::union(found))
      }
      // `exit()` and `quit()`, as the `site` module sets them up: they raise `SystemExit`.
      ("exit" | "quit", [] | [_]) => {
        for arg in args {
          self.infer_expr(*arg);
        }
        Some(Ty::Never)
      }
      // Numbers: a list of them on Python 2, an object that gives them on Python 3, which is
      // gone through the same way. Not with something else, which is asked for a number.
      ("range" | "xrange", bounds) if (1..=3).contains(&bounds.len()) => {
        let tys: Vec<Ty> = bounds.iter().map(|bound| self.infer_expr(*bound)).collect();
        if !tys
          .iter()
          .all(|ty| matches!(self.load(ty), Ty::Int(_) | Ty::Bool(_)))
        {
          // An object's `__index__` gives the bound, as for any builtin that keeps nothing.
          for ty in &tys {
            self.touch_dunders(name, ty);
          }
          return Some(Ty::External);
        }
        let python2 = self.python.0 < 3 || self.module.python2;
        Some(if python2 && name == "range" {
          self.alloc(Ty::List(Box::new(Ty::Int(None)), None))
        } else {
          Ty::Iterable(Box::new(Ty::Int(None)))
        })
      }
      // New, empty collections.
      ("list", []) => Some(self.alloc(Ty::list_of(Vec::new()))),
      ("set", []) => Some(self.alloc(Ty::Set(Box::new(Ty::Never)))),
      ("tuple", []) => Some(Ty::Tuple(Vec::new())),
      ("dict", []) => Some(self.alloc(Ty::dict_of(ty::Entries::new()))),
      // `dict(pairs)`: a dict of what the pairs hold, the later of two with one key kept; a
      // copy of a dict given. What is not pairs is not followed here.
      ("dict", [iterable]) => {
        self.pairs_wanted = Some(*iterable);
        let ty = self.read_only(*iterable);
        self.pairs_wanted = None;
        let held = self.load(&ty);
        if let Ty::Dict { .. } = held {
          return Some(self.alloc(held));
        }
        let pairs: Option<Vec<Ty>> = match &held {
          Ty::Tuple(items) => Some(items.clone()),
          Ty::List(_, Some(items)) => Some((**items).clone()),
          _ => None,
        };
        // Each pair known, in order: under keys written out, what each holds.
        if let Some(pairs) = pairs {
          let mut entries = Some(ty::Entries::new());
          let mut keys = Vec::new();
          let mut values = Vec::new();
          for pair in &pairs {
            let Ty::Tuple(pair) = pair else {
              entries = None;
              keys.push(Ty::External);
              values.push(Ty::External);
              continue;
            };
            let [key, value] = pair.as_slice() else {
              return None;
            };
            match (ty::Key::of(key), &mut entries) {
              (Some(name), Some(entries)) => {
                let entry = ty::Entry {
                  value: value.clone(),
                  present: true,
                };
                entries.insert(name, entry);
              }
              _ => entries = None,
            }
            keys.push(key.clone());
            values.push(value.clone());
          }
          let made = match entries {
            Some(entries) => Ty::dict_of(entries),
            None => Ty::dict(
              super::collections::element_of(keys),
              super::collections::element_of(values),
            ),
          };
          return Some(self.alloc(made));
        }
        // Pairs, as many as they are: each key any of the first items, each value any of the
        // second.
        let element = self.elements_consumed(*iterable, &ty, held);
        let members = match &element {
          Ty::Union(members) => members.clone(),
          element => vec![element.clone()],
        };
        let mut keys = Vec::new();
        let mut values = Vec::new();
        for member in &members {
          match member {
            Ty::Tuple(pair) if pair.len() == 2 => {
              keys.push(pair[0].clone());
              values.push(pair[1].clone());
            }
            Ty::Never => {}
            _ => return Some(self.alloc(Ty::dict(Ty::External, Ty::External))),
          }
        }
        let made = Ty::dict(
          super::collections::element_of(keys),
          super::collections::element_of(values),
        );
        Some(self.alloc(made))
      }
      // Builtins whose result holds the elements of their argument: the same objects.
      ("list" | "sorted", [iterable]) => {
        // `list(name)`, of a tuple or list whose items are known: those, in order.
        let held = self.peek_name(*iterable).map(|held| self.load(&held));
        let elements = self.consume_iterable(*iterable);
        let items = match (name, held) {
          ("list", Some(Ty::Tuple(items))) => Some(items),
          ("list", Some(Ty::List(_, Some(items)))) => Some(*items),
          _ => None,
        };
        Some(self.alloc(match items {
          Some(items) => Ty::list_of(items),
          None => Ty::List(Box::new(elements), None),
        }))
      }
      ("set" | "frozenset", [iterable]) => {
        // What it is made of, if those are strings written out, or a dict's keys known one by
        // one: those strings exactly.
        let written = match &module.exprs[*iterable] {
          Expr::List(items) | Expr::Tuple(items) | Expr::Set(items) => self.strings_written(items),
          _ => None,
        };
        // `set(d)` or `set(d.keys())`, `d` read without running anything.
        let held = match &module.exprs[*iterable] {
          Expr::Call {
            callee,
            args,
            keywords,
          } if args.is_empty() && keywords.is_empty() => match &module.exprs[*callee] {
            Expr::Attribute { object, attr } if attr == "keys" => self.peek_name(*object),
            _ => None,
          },
          _ => self.peek_name(*iterable),
        };
        let elements = self.consume_iterable(*iterable);
        let keys = held.and_then(|held| {
          let dict = self.load(&held);
          let entries = dict.entries()?;
          entries
            .values()
            .all(|entry| entry.present)
            .then(|| Ty::exact_strings(entries.keys().cloned()))
        });
        let elements = written.or(keys).unwrap_or(elements);
        Some(self.alloc(Ty::Set(Box::new(elements))))
      }
      ("tuple" | "reversed" | "iter", [iterable]) => {
        Some(Ty::Iterable(Box::new(self.consume_iterable(*iterable))))
      }
      ("enumerate", [iterable] | [iterable, _]) => {
        let elements = self.consume_iterable(*iterable);
        Some(Ty::Iterable(Box::new(Ty::Tuple(vec![
          Ty::Int(None),
          elements,
        ]))))
      }
      ("zip", iterables) if !iterables.is_empty() => {
        let elements = iterables
          .iter()
          .map(|iterable| self.consume_iterable(*iterable))
          .collect();
        Some(Ty::Iterable(Box::new(Ty::Tuple(elements))))
      }
      ("max" | "min", [iterable]) => Some(self.consume_iterable(*iterable)),
      // `next` asks an iterator for its next item: it need not be iterable itself.
      ("next", [iterator]) => {
        let ty = self.infer_expr(*iterator);
        Some(match self.call_dunder(&ty, "__next__", Vec::new()) {
          Some(item) => item,
          None => {
            let held = self.load(&ty);
            match held {
              Ty::Instance { .. } => {
                self.escape_expr(*iterator, &ty);
                Ty::External
              }
              held => self.elements_consumed(*iterator, &ty, held),
            }
          }
        })
      }
      // The function is called with one element from each iterable.
      ("map", [function, iterables @ ..]) if !iterables.is_empty() => {
        let function = self.infer_expr(*function);
        let elements = iterables
          .iter()
          .map(|iterable| self.consume_iterable(*iterable))
          .collect();
        // The function is called as the result is gone through, if it is: a call that fails,
        // on every path or some, does not fail here.
        self.conditional += 1;
        self.quiet += 1;
        let produced = self.call_with(&function, elements);
        self.quiet -= 1;
        self.conditional -= 1;
        Some(Ty::Iterable(Box::new(produced)))
      }
      ("filter", [function, iterable]) => {
        let function = self.infer_expr(*function);
        let elements = self.consume_iterable(*iterable);
        self.conditional += 1;
        self.quiet += 1;
        self.call_with(&function, vec![elements.clone()]);
        self.quiet -= 1;
        self.conditional -= 1;
        Some(Ty::Iterable(Box::new(elements)))
      }
      ("max" | "min", several) if several.len() > 1 => {
        let tys: Vec<Ty> = several.iter().map(|arg| self.infer_expr(*arg)).collect();
        Some(Ty::union(tys))
      }
      // What a class holds under the name of a method made one of these ways.
      ("staticmethod" | "classmethod" | "property", [function]) => {
        let function_ty = self.infer_expr(*function);
        if !matches!(function_ty, Ty::Function { .. }) {
          self.escape_expr(*function, &function_ty);
          return Some(Ty::External);
        }
        let kind = match name {
          "staticmethod" => DescriptorKind::Static,
          "classmethod" => DescriptorKind::Class,
          _ => DescriptorKind::Property,
        };
        Some(Ty::Descriptor(kind, Box::new(function_ty)))
      }
      ("callable", [object]) => {
        let object_ty = self.infer_expr(*object);
        Some(Ty::Bool(self.is_callable(&object_ty)))
      }
      // `super()` in a method, and the older `super(Class, self)`.
      ("super", []) => {
        let func = self.fn_stack.last()?.func?;
        let class = self.functions[func].class;
        let receiver = self
          .def(func)
          .params
          .first()
          .and_then(|param| self.scope.lookup(&param.name));
        let receiver = receiver.cloned();
        Some(match (class, receiver) {
          (Some(class), Some(receiver)) => self.super_of(class, receiver),
          _ => Ty::External,
        })
      }
      ("super", [class, object]) => {
        let class_ty = self.infer_expr(*class);
        let object_ty = self.infer_expr(*object);
        Some(match class_ty {
          Ty::Class { id, .. } => self.super_of(id, object_ty),
          // What the object is looked up on is not known: whatever runs has it.
          _ => {
            self.escape(&object_ty);
            Ty::External
          }
        })
      }
      // Whether a class inherits from another, as its bases say.
      ("issubclass", [object, class]) => {
        let object_ty = self.infer_expr(*object);
        let class_ty = self.infer_expr(*class);
        Some(Ty::Bool(self.subclass_of(&object_ty, &class_ty)))
      }
      ("int" | "float" | "bool" | "str" | "repr", [value]) => {
        let value_ty = self.infer_expr(*value);
        Some(self.convert(name, &value_ty))
      }
      ("int", [value, base]) => {
        let value_ty = self.infer_expr(*value);
        self.infer_expr(*base);
        self.touch_dunders(name, &value_ty);
        Some(Ty::Int(None))
      }
      ("int", []) => Some(Ty::Int(Some(0))),
      ("float", []) => Some(Ty::Float(Some(0.0))),
      ("bool", []) => Some(Ty::Bool(Some(false))),
      ("str", []) => Some(Ty::Str(Some(String::new()))),
      ("len", [object]) => {
        let object_ty = self.infer_expr(*object);
        let known = match &object_ty {
          Ty::Tuple(items) => Some(items.len() as i64),
          Ty::Str(Some(value)) => Some(value.chars().count() as i64),
          Ty::Ref(_) => match self.call_dunder(&object_ty, "__len__", Vec::new()) {
            Some(Ty::Int(known)) => known,
            _ => None,
          },
          _ => None,
        };
        Some(Ty::Int(known))
      }
      _ => None,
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
          Ty::List(..) | Ty::Set(..) | Ty::Dict { .. } | Ty::Tuple(_) | Ty::Str(_) => {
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
              && !self.probed.contains(name)
              && !self.assigned_not_on_self.contains(name)
              && self.stub_lacks(actual, name).is_some() =>
            {
              self.relied_on_stub.set(true);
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

  /// Whether a value of type `ty` can be called at all, when that is certain either way.
  pub(super) fn is_callable(&self, ty: &Ty) -> Option<bool> {
    let held = self.load(ty);
    match &held {
      Ty::Function { .. } | Ty::Class { .. } | Ty::BoundMethod { .. } | Ty::Stub(_) => Some(true),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::List(..)
      | Ty::Tuple(_)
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
      _ => None,
    }
  }

  /// Whether a value of type `ty` is a class, when that is certain either way: an object of a
  /// class built only from the project's is not, unless that class is a metaclass.
  fn is_class(&self, ty: &Ty) -> Option<bool> {
    // What a declared object is is taken on trust, not known.
    if self.scope.heap.is_declared(ty) {
      return None;
    }
    match &self.load(ty) {
      Ty::Class { .. } => Some(true),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::Str(_)
      | Ty::None
      | Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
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

  pub(super) fn is_iterable(&self, ty: &Ty) -> Option<bool> {
    let held = self.load(ty);
    match &held {
      Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::Str(_)
      | Ty::Iterable(_) => Some(true),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::Function { .. }
      | Ty::BoundMethod { .. } => Some(false),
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

  /// Why `actual` cannot be called with `positional` positional arguments (`None`: any number)
  /// and these keyword arguments, or `None` if it can, or if that is not known.
  fn call_problem(
    &self,
    actual: &Ty,
    positional: Option<usize>,
    keywords: &[String],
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
        } else if !param.has_default && !keywords.contains(&param.name) {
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
    if !self.assigned_attributes.contains(attr) {
      return false;
    }
    if self.assigned_not_on_self.contains(attr)
      || self.assigned_on_self_outside_methods.contains(attr)
    {
      return true;
    }
    let related: std::collections::HashSet<ClassId> = family
      .iter()
      .flat_map(|member| self.classes[*member].mro.iter().copied())
      .collect();
    let unbound = self.unbound.borrow();
    self.functions.iter().enumerate().any(|(id, info)| {
      info.def.on_first.stores.iter().any(|stored| stored == attr)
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
    (on_self && !def.is_decorated && !implicit).then_some((method, class))
  }

  pub(super) fn check_self_calls(&mut self) {
    let here = (self.module, self.current);
    for call in std::mem::take(&mut self.self_calls) {
      let class = call.class;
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
          _ => unknown = true,
        }
      }
      // The class's own first: it is the one an error is reported against.
      candidates.sort_by_key(
        |candidate| !matches!(candidate, Ty::Function { id: found, .. } if *found == id),
      );
      let placeholder = |def: &hir::FunctionDef| {
        def.is_declaration
          || def
            .body
            .iter()
            .all(|stmt| matches!(stmt, Stmt::Raise { .. } | Stmt::Pass | Stmt::Expr(_)))
      };
      let function = |candidate: &Ty| match candidate {
        Ty::Function { id, .. } => *id,
        _ => unreachable!("only functions are candidates"),
      };
      unknown |= candidates.iter().any(|candidate| {
        let def = self.def(function(candidate));
        def.is_decorated || placeholder(def) || (def.params.is_empty() && !def.has_varargs)
      });
      if unknown {
        continue;
      }
      self.current = call.module;
      self.module = &self.modules[call.module];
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
    let generator = def.is_deferred && def.is_generator;
    if (def.is_deferred && !generator) || !self.requirements_hold(*id) {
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
        Some(GENERATOR_NOTE)
      } else if self.functions[*id].stub_constrained.contains(&param.name) {
        Some(super::STUB_SIGNATURE_NOTE)
      } else if on_stub {
        Some(super::STUB_CLASS_NOTE)
      } else if on_element {
        Some(ELEMENT_NOTE)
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
      Some(note) => Diagnostic::warning("type::duck-constraint", message, span).with_note(note),
      None => Diagnostic::error("type::duck-constraint", message, span),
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
    let params = &def.params[skip..];
    let mut bound: Vec<Bound> = vec![None; params.len()];
    let mut extra_keywords = Vec::new();

    let positional: Vec<usize> = (0..params.len())
      .filter(|i| params[*i].kind != ParamKind::KeywordOnly)
      .collect();
    let given = call.args.len() + call.handed.positional.len();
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
        Diagnostic::error(
          "type::arity",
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
        Diagnostic::error("type::keyword-argument", problem, module.span(arg)).with_label_in(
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

    let missing: Vec<String> = params
      .iter()
      .zip(&bound)
      .filter(|(param, bound)| !param.has_default && bound.is_none())
      .map(|(param, _)| format!("`{}`", param.name))
      .collect();
    if !missing.is_empty() {
      self.report(
        Diagnostic::error(
          "type::missing-argument",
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
    })
  }

  /// Calls `func` with `call`'s arguments (after `receiver`, for a method). Returns the returned
  /// type and the function's frame on return, or why the body was not evaluated.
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
    if self.functions[func].altered || self.functions[func].replaced {
      return Err(Skipped::NotRun);
    }
    let skip = usize::from(receiver.is_some());
    if def.params.len() < skip {
      // A method without a `self` parameter: the object goes to `*args`, if there is one.
      return Err(if def.has_varargs {
        Skipped::NotRun
      } else {
        Skipped::Rejected
      });
    }
    let Binding {
      params: bound,
      extra_positional,
      extra_keywords,
      maybe,
      extra_maybe,
    } = self
      .bind_args(callee_name, func, skip, call)
      .ok_or(Skipped::Rejected)?;
    // The parameters given positional arguments.
    let positional: Vec<(&str, ExprId)> = def.params[skip..]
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
    let later = def.is_generator;
    let required = (!def.is_deferred || later) && self.requirements_hold(func);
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
    let checked = def.params[skip..].iter().zip(&constraints[skip..]);
    for (index, ((param, (_, constraint)), bound)) in checked.zip(&bound).enumerate() {
      let Some((arg, arg_ty)) = bound else {
        continue;
      };
      // What may not be passed at all is not proven to be passed.
      if maybe.contains(&index) {
        continue;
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
          let mut diagnostic = if later {
            Diagnostic::warning("type::duck-constraint", message, module.span(*arg))
              .with_note(GENERATOR_NOTE)
          } else if stub_based {
            Diagnostic::warning("type::duck-constraint", message, module.span(*arg))
              .with_note(super::STUB_SIGNATURE_NOTE)
          } else if on_stub {
            Diagnostic::warning("type::duck-constraint", message, module.span(*arg))
              .with_note(super::STUB_CLASS_NOTE)
          } else if on_element {
            Diagnostic::warning("type::duck-constraint", message, module.span(*arg))
              .with_note(ELEMENT_NOTE)
          } else {
            ok = false;
            Diagnostic::error("type::duck-constraint", message, module.span(*arg))
          };
          diagnostic = diagnostic.with_label_in(
            self.file_of(func),
            param.span,
            format!(
              "`{callee_name}` requires `{}` to be `{constraint}`",
              param.name
            ),
          );
          self.report(diagnostic);
        }
      }
      // Then against what the parameter is declared to be, which Python does not enforce.
      if !proven && let Some(annotation) = &param.annotation {
        let declared = self.resolve(self.functions[func].module, annotation);
        if self.fits(arg_ty, &declared) == Some(false) {
          let message = format!(
            "`{}` is passed as `{}`, which is declared `{annotation}`",
            self.show(arg_ty),
            param.name
          );
          self.report(
            Diagnostic::warning("type::annotation", message, module.span(*arg)).with_label_in(
              self.file_of(func),
              param.span,
              format!("`{}` is declared here", param.name),
            ),
          );
        }
      }
    }
    if !ok {
      return Err(Skipped::Rejected);
    }

    if def.is_deferred && !def.is_generator {
      // The call only creates a coroutine; the body runs later, if at all.
      return Err(Skipped::Deferred);
    }
    // `...` for a body, and a declared return: it says what the function gives, not how.
    if def.is_declaration && def.returns.is_some() {
      return Err(Skipped::Declared);
    }

    let mut arg_tys: Vec<Ty> = receiver.into_iter().collect();
    // A default is an expression of the module the function is defined in.
    let caller = (self.module, self.current);
    self.current = self.functions[func].module;
    self.module = &self.modules[self.current];
    for (index, (param, bound)) in def.params[skip..].iter().zip(bound).enumerate() {
      arg_tys.push(match (bound, param.default) {
        (Some((_, ty)), Some(default)) if maybe.contains(&index) => {
          Ty::union([ty, self.default_ty(default)])
        }
        (Some((_, ty)), _) => ty,
        (None, Some(default)) => self.default_ty(default),
        (None, None) => Ty::External,
      });
    }
    (self.module, self.current) = caller;
    if def.is_generator {
      // The call only creates a generator; the body runs later, if at all.
      self.generated =
        self.generator_elements(func, arg_tys, extra_positional, extra_keywords, extra_maybe);
      return Err(Skipped::Deferred);
    }
    self
      .eval_call(func, arg_tys, extra_positional, extra_keywords, extra_maybe)
      .ok_or(Skipped::NotRun)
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
      self.scope.forget_values(&self.rebound_here());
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

  /// The type of a parameter's default value. Only literals are evaluated: anything else
  /// depends on the scope the function was defined in, which a call no longer has.
  fn default_ty(&mut self, default: ExprId) -> Ty {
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
    if def.is_deferred {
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
    self
      .eval_call(func, args, extra, Vec::new(), Vec::new())
      .map(|(ret, _)| ret)
  }

  pub(super) fn eval_call(
    &mut self,
    func: FuncId,
    args: Vec<Ty>,
    extra_positional: Vec<Ty>,
    extra_keywords: Vec<(String, Ty)>,
    extra_maybe: Vec<(String, Ty)>,
  ) -> Option<(Ty, Frame)> {
    if self.exhausted
      || self.call_depth >= MAX_CALL_DEPTH
      || self.functions[func].active >= MAX_REENTRY
    {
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
      return None;
    }
    let def = self.def(func);
    let given = Handed {
      positional: extra_positional.clone(),
      keywords: extra_keywords.clone(),
      maybe_keywords: extra_maybe.clone(),
    };
    // `**kwargs` holds both: what it holds under each, when their names are all known.
    let entries = (!extra_maybe.iter().any(|(name, _)| name == ANY_KEYWORD)).then(|| {
      let certain = extra_keywords.iter().map(|keyword| (keyword, true));
      let maybe = extra_maybe.iter().map(|keyword| (keyword, false));
      let mut entries = ty::Entries::new();
      for ((name, value), present) in certain.chain(maybe) {
        let entry = ty::Entry {
          value: value.clone(),
          present,
        };
        entries.insert(ty::Key::Str(name.clone()), entry);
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
      frame.vars.insert(param.name.clone(), ty);
    }
    if let Some(name) = &def.vararg {
      frame.vars.insert(name.clone(), Ty::Tuple(extra_positional));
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
          .map(Box::new),
      });
      frame.vars.insert(name.clone(), kwargs);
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
      let budget = match self.making_class.is_empty() {
        true => CALL_BUDGET,
        false => METACLASS_BUDGET,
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

  /// `getattr(object, "attr")`: read as `object.attr` would be. A property's getter runs, and
  /// so may `__get__` and `__getattr__`. Not an error if it is missing: `getattr` is how code
  /// asks for a name it is not sure of.
  fn read_named(&mut self, object: ExprId, object_ty: &Ty, attr: &str) -> Ty {
    // A method of a list, set or dict, to be called unseen.
    if matches!(
      self.load(object_ty),
      Ty::List(_, _) | Ty::Set(_) | Ty::Dict { .. }
    ) {
      self.escape_expr(object, object_ty);
    }
    if let Some(getter) = self.property_getter(object_ty, attr) {
      return self.read_property(object_ty, &getter);
    }
    if let Some(answered) = self.follow_read_hook(object_ty, attr) {
      return answered;
    }
    self.run_read_hooks(object_ty, attr);
    self
      .lookup_attribute(object_ty, attr)
      .unwrap_or(Ty::External)
  }

  /// A call whose arguments are not known (see [`hir::Expr::UnpackingCall`]): what is called
  /// runs with them, unseen. What is handed to it may be changed or kept, and what it gives
  /// back is not known. The rest of the function is followed as before.
  pub(super) fn infer_unpacking_call(&mut self, callee: ExprId, values: &[ExprId]) -> Ty {
    let module = self.module;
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
    let handed: Vec<Ty> = values.iter().map(|value| self.infer_expr(*value)).collect();
    for ty in &handed {
      self.escape(ty);
    }
    match &callee_ty {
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
        for method in self.methods_of(*id) {
          self.run_unseen(method);
        }
      }
      other => {
        self.escape(other);
        if let Some((object, object_ty)) = receiver {
          self.escape_expr(object, &object_ty);
        }
      }
    }
    Ty::External
  }

  /// `owner.__new__(made)`, where both are classes of the project, `made` is `owner` or a
  /// subclass of it, and nothing `made` is built from has a `__new__` or a metaclass: that is
  /// `object.__new__`, which makes an object of `made` without running `__init__`. How an
  /// object is copied (peewee's `clone`), with its `__dict__` then filled in.
  fn object_new(&mut self, owner: ExprId, made: ExprId) -> Option<Ty> {
    let Ty::Class { id: owner, .. } = self.infer_expr(owner) else {
      return None;
    };
    let Ty::Class { id: class, name } = self.infer_expr(made) else {
      return None;
    };
    let info = &self.classes[class];
    let plain = info.mro.contains(&owner)
      && !info.outside
      && !info.construction_unknown
      && self.class_attribute(class, "__new__").is_none();
    plain.then(|| {
      self.alloc(Ty::Instance {
        class,
        name,
        attrs: IndexMap::new(),
        partial: false,
      })
    })
  }

  /// `Class(args)`: runs `__init__` on a fresh instance to learn its attributes.
  fn instantiate(&mut self, class: ClassId, name: String, call: &CallArgs<'_>) -> Ty {
    let instance = self.alloc(Ty::Instance {
      class,
      name: name.clone(),
      attrs: IndexMap::new(),
      partial: false,
    });
    let init = self.class_attribute(class, "__init__").cloned();
    // `__new__`, a metaclass, or an `__init__` that is not a plain function: what calling the
    // class gives is not known, and whatever runs gets the arguments.
    if self.classes[class].construction_unknown || matches!(init, Some(Ty::External)) {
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
      let has_args = !call.is_empty();
      // An inherited `__init__` we cannot see may take anything.
      if init.is_none() && has_args && !self.is_opaque(class) {
        self.error(
          "type::arity",
          format!("`{name}` takes no arguments"),
          self.module.span(call.call),
        );
      }
      return instance;
    };

    let self_param = self.def(id).params.first().map(|p| p.name.clone());
    let result = self.call_function(&name, id, &params, Some(instance.clone()), call);
    match (result, self_param) {
      (Ok((_, mut frame)), Some(self_param)) => match frame.vars.swap_remove(&self_param) {
        // The object as `__init__` left it.
        Some(after) if after == instance => after,
        // `__init__` rebound its first parameter, or the object escaped: not known.
        _ => Ty::External,
      },
      // `__init__` was not followed (too deep, too much work, no `self` to follow it by), so
      // what it set on the object is not known.
      (Err(skipped), _) => {
        if skipped != Skipped::Rejected {
          self.unevaluated(id, skipped);
          self.escape_args(call);
        }
        // A constructor that is only declared makes what the class is declared to be.
        if skipped == Skipped::Declared && !self.classes[class].construction_unknown {
          let made = Ty::Instance {
            class,
            name: name.clone(),
            attrs: IndexMap::new(),
            partial: true,
          };
          return self.declared_value(&made);
        }
        Ty::External
      }
      (Ok(_), None) => Ty::External,
    }
  }
}

impl TyCheck<'_> {
  /// A call of a function or class of the standard library, checked against what its stub
  /// says it takes: each of its signatures, overloads and versions. What a stub says is not
  /// proven, so what is found is a warning, and only when no signature takes the call.
  /// A copy of `value`, as `copy.copy` makes it, or `copy.deepcopy` with `deep`: a new list,
  /// set, dict or object of a class of the project holding what the original does, or, deep,
  /// copies of it. A class, function or value that does not change is itself. `None` where
  /// the copy runs code of the project's (a class that says how it is copied) or what is
  /// copied is not known. `copied`: the objects copied so far, with their copies.
  fn copy_of(&mut self, value: &Ty, deep: bool, copied: &mut Vec<(ObjectRef, Ty)>) -> Option<Ty> {
    const HOOKS: &[&str] = &[
      "__copy__",
      "__deepcopy__",
      "__reduce__",
      "__reduce_ex__",
      "__getstate__",
      "__setstate__",
      "__getnewargs__",
      "__getnewargs_ex__",
      "__new__",
      "__getattr__",
    ];
    let copy_held = |this: &mut Self, copied: &mut Vec<(ObjectRef, Ty)>, held: &Ty| match deep {
      true => this.copy_of(held, deep, copied),
      false => Some(held.clone()),
    };
    match value {
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::Class { .. }
      | Ty::Function { .. }
      | Ty::Module(_) => Some(value.clone()),
      Ty::Tuple(items) => {
        let mut copies = Vec::new();
        for item in items {
          copies.push(copy_held(self, copied, item)?);
        }
        Some(Ty::Tuple(copies))
      }
      Ty::Ref(target) => {
        if let Some((_, copy)) = copied.iter().find(|(object, _)| object.id == target.id) {
          return Some(copy.clone());
        }
        if self.scope.heap.is_summary(*target) || self.scope.heap.is_declared(value) {
          return None;
        }
        let contents = self.scope.heap.contents(*target);
        if let Ty::Instance { class, .. } = &contents {
          let info = &self.classes[*class];
          if info.outside || info.reads_hooked {
            return None;
          }
          // Defined by a class it is made of. (A class handed to code not followed may be given
          // one, which is far-fetched; what it is given by name, less so.)
          let defines = |hook: &&str| {
            info.mro.iter().any(|base| {
              let base = &self.classes[*base];
              base.attrs.contains_key(*hook) || base.set_by_name || base.replaced
            })
          };
          if HOOKS.iter().any(defines) {
            return None;
          }
        }
        // Made first, so that what holds itself holds its copy.
        let copy = self.alloc(contents.emptied());
        copied.push((*target, copy.clone()));
        let contents = match contents {
          Ty::Instance {
            class,
            name,
            attrs,
            partial,
          } => {
            let mut copies = indexmap::IndexMap::new();
            for (attr, held) in attrs {
              copies.insert(attr, copy_held(self, copied, &held)?);
            }
            Ty::Instance {
              class,
              name,
              attrs: copies,
              partial,
            }
          }
          Ty::List(element, _) => Ty::List(Box::new(copy_held(self, copied, &element)?), None),
          Ty::Set(element) => Ty::Set(Box::new(copy_held(self, copied, &element)?)),
          Ty::Dict {
            key,
            value,
            entries,
          } => {
            let entries = match entries {
              Some(entries) => {
                let mut copies = ty::Entries::new();
                for (name, entry) in *entries {
                  let entry = ty::Entry {
                    value: copy_held(self, copied, &entry.value)?,
                    present: entry.present,
                  };
                  copies.insert(name, entry);
                }
                Some(Box::new(copies))
              }
              None => None,
            };
            Ty::Dict {
              key: Box::new(copy_held(self, copied, &key)?),
              value: Box::new(copy_held(self, copied, &value)?),
              entries,
            }
          }
          _ => return None,
        };
        let Ty::Ref(made) = &copy else {
          return None;
        };
        self.scope.heap.store(*made, contents);
        Some(copy)
      }
      Ty::Union(members) => {
        let mut copies = Vec::new();
        for member in members {
          copies.push(copy_held(self, copied, member)?);
        }
        Some(Ty::union(copies))
      }
      // A copy of a method copies what it is bound to, as that says.
      Ty::BoundMethod { .. } | Ty::Super { .. } => None,
      // What is not known, copied, is not known either.
      _ => Some(Ty::External),
    }
  }

  fn call_stub(&mut self, stub: &crate::ty::StubRef, call: &CallArgs<'_>) -> Ty {
    let item = self.stdlib.get(stub.id);
    // `inspect.isclass(value)`, when what the value is says.
    if let StubItem::Function { name, source, .. } = &*item
      && name == "inspect.isclass"
      && source == "inspect"
      && let ([value], true) = (call.arg_tys.as_slice(), call.keywords.is_empty())
      && let Some(class) = self.is_class(value)
    {
      return Ty::Bool(Some(class));
    }
    // `copy.copy(value)` and `copy.deepcopy(value)`, of what the copy can be worked out for.
    if let StubItem::Function { name, source, .. } = &*item
      && source == "copy"
      && let ([value], true) = (call.arg_tys.as_slice(), call.keywords.is_empty())
      && matches!(name.as_str(), "copy.copy" | "copy.deepcopy")
    {
      let deep = name == "copy.deepcopy";
      if let Some(copied) = self.copy_of(value, deep, &mut Vec::new()) {
        return copied;
      }
    }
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
        let made = if self.stdlib.makes_instances(module, class) {
          Ty::StubInstance(stub.clone(), Vec::new())
        } else {
          Ty::External
        };
        match self.stdlib.constructor(module, class) {
          Some(signatures) => (signatures, 1, true, source.clone(), Some(made), Vec::new()),
          None => {
            self.escape_args(call);
            return made;
          }
        }
      }
    };
    let name = item.name().to_string();
    let keywords: Vec<&str> = call.keywords.iter().map(|(k, _)| k.as_str()).collect();
    let bindings: Vec<Result<Vec<Option<usize>>, String>> = signatures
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
      if !py2_only && let Some(Err(reason)) = bindings.first() {
        self.report(
          Diagnostic::warning(
            "type::arity",
            format!("`{name}` cannot be called this way: {reason}"),
            span,
          )
          .with_note(super::STUB_SIGNATURE_NOTE),
        );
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
        for (param, bound) in def.params[skip..].iter().zip(binding.iter()) {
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
      if let Some(((param, annotation), (expr, ty))) = first {
        let message = format!(
          "`{}` is passed as `{param}` of `{name}`, which is declared `{annotation}`",
          self.show(&ty)
        );
        let expr_span = self.module.span(expr);
        self.report(
          Diagnostic::warning("type::annotation", message, expr_span)
            .with_note(super::STUB_SIGNATURE_NOTE),
        );
      }
    }
    // A parameter of the function being defined, passed where every signature needs
    // something it can iterate over or call: the function needs it too, as far as the stub
    // is right.
    for (position, (expr, _)) in arguments.iter().enumerate() {
      let Expr::Name(param) = &self.module.exprs[*expr] else {
        continue;
      };
      if !self.scope.is_open_param(param) {
        continue;
      }
      let each = |test: fn(&Ty) -> bool| {
        declared
          .iter()
          .all(|per_argument| test(&per_argument[position].ty))
      };
      let required = if each(|ty| matches!(ty, Ty::Iterable(_))) {
        self.scope.constrain_param_elements(param, &Ty::External)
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
    self.escape_args(call);
    // Declared never to return, by every signature that takes the call.
    let never = accepted.iter().all(|(def, _)| {
      def.returns.as_ref().is_some_and(|annotation| {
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
    // What it returns, when every signature that takes the call says the same.
    let returns: Vec<Ty> = accepted
      .iter()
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
    match returns.split_first() {
      Some((first, rest)) if *first != Ty::External && rest.iter().all(|other| other == first) => {
        let first = first.clone();
        self.declared_value(&first)
      }
      _ => Ty::External,
    }
  }
}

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
  fn findings_mark(&self) -> FindingsMark {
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
  fn take_findings(&mut self, mark: &FindingsMark) -> Findings {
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

  /// Puts back what every one of several callees found, as the first found it.
  fn keep_common_findings(&mut self, found_by_each: Vec<Findings>) {
    let mut each = found_by_each.into_iter();
    let Some(first) = each.next() else {
      return;
    };
    let rest: Vec<Findings> = each.collect();
    let common = |list: Found, pick: &dyn Fn(&Findings) -> &Found| -> Found {
      list
        .into_iter()
        .filter(|(module, diagnostic)| {
          rest.iter().all(|other| {
            pick(other).iter().any(|(other_module, other)| {
              other_module == module
                && other.span == diagnostic.span
                && other.code == diagnostic.code
            })
          })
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
      .any(|frame| frame.catches.catches("type::arity"));
    let constraint_caught = self
      .catching
      .iter()
      .any(|frame| frame.catches.catches("type::duck-constraint"));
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
          .any(|known| known.span == span && known.code == "type::swapped-arguments")
        {
          continue;
        }
        reported.push(
          Diagnostic::warning(
            "type::swapped-arguments",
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
) -> Result<Vec<Option<usize>>, String> {
  let Some(params) = def.params.get(skip..) else {
    return if def.has_varargs {
      Ok(Vec::new())
    } else {
      Err("it takes no arguments".to_string())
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
        return Err(format!(
          "it takes at most {} positional argument(s), but {positional} were given",
          by_position.len()
        ));
      }
    }
  }
  for (offset, keyword) in keywords.iter().enumerate() {
    let index = params
      .iter()
      .position(|param| param.name == *keyword && !positional_only(param));
    match index {
      Some(index) if bound[index].is_some() => {
        return Err(format!("`{keyword}` is given twice"));
      }
      Some(index) => bound[index] = Some(positional + offset),
      None if def.has_kwargs => {}
      None => return Err(format!("it takes no argument named `{keyword}`")),
    }
  }
  if let Some((param, _)) = params
    .iter()
    .zip(&bound)
    .find(|(param, bound)| bound.is_none() && !param.has_default)
  {
    return Err(format!("it is missing `{}`", param.name));
  }
  Ok(bound)
}

/// Builtin classes an object of a class of the project is never an instance of, unless the
/// class inherits from something outside the project.
const BUILTIN_CLASSES: &[&str] = &[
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
];

impl TyCheck<'_> {
  /// `isinstance(object, class)`, when it is known: `class` (written as `class_expr`) is a
  /// class of the project, a builtin class, or a tuple of those.
  fn instance_of(&self, object: &Ty, class_expr: ExprId, class: &Ty) -> Option<bool> {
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
    // Everything is an `object`, and every class a `type`.
    if let Expr::Name(name) = &module.exprs[class_expr]
      && self.scope.lookup(name).is_none()
      && !module.bound_names.contains(name)
    {
      match (name.as_str(), object) {
        ("object", _) => return Some(true),
        ("type", Ty::Class { .. }) => return Some(true),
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
    // A value of a builtin type: never an instance of a class of the project, and an instance
    // of the builtin classes its type is.
    let builtin: Option<&[&str]> = match self.load(object) {
      Ty::None => Some(&["NoneType"]),
      Ty::Int(_) => Some(&["int"]),
      Ty::Bool(_) => Some(&["bool", "int"]),
      Ty::Float(_) => Some(&["float"]),
      Ty::Str(_) => Some(&["str"]),
      Ty::List(_, _) => Some(&["list"]),
      Ty::Tuple(_) => Some(&["tuple"]),
      Ty::Dict { .. } => Some(&["dict"]),
      Ty::Set(_) => Some(&["set"]),
      Ty::Function { .. } => Some(&["function"]),
      Ty::BoundMethod { .. } => Some(&["method"]),
      _ => None,
    };
    if let Some(builtin) = builtin {
      return match (class, &module.exprs[class_expr]) {
        (Ty::Class { id, .. }, _) => (!self.classes[*id].checks_instances).then_some(false),
        // A class of `types`: what the interpreter makes functions, generators and modules
        // of. None is a base of a builtin type, nor an abstract class others register with.
        (Ty::Stub(stub), _) => match &*self.stdlib.get(stub.id) {
          StubItem::Class { source, name, .. } if source == "types" => {
            let name = name.rsplit('.').next().unwrap_or(name);
            Some(builtin.contains(&name))
          }
          _ => None,
        },
        (_, Expr::Name(name))
          if BUILTIN_CLASSES.contains(&name.as_str())
            && self.scope.lookup(name).is_none()
            && !module.bound_names.contains(name) =>
        {
          Some(builtin.contains(&name.as_str()))
        }
        _ => None,
      };
    }
    let made_as = self.class_of(object)?;
    // A class that says it is another (`__class__ = dict`, a proxy's `__class__` property):
    // `isinstance` believes it.
    if self.class_attribute(made_as, "__class__").is_some() {
      return None;
    }
    let inherits_outside = self.classes[made_as]
      .mro
      .iter()
      .any(|base| self.classes[*base].outside);
    let only_the_projects = !inherits_outside && !self.is_opaque(made_as);
    match class {
      Ty::Class { id, .. } => self.is_instance_of(made_as, *id),
      // A class of `types`, which is no base of a class built only from the project's.
      Ty::Stub(stub) if matches!(&*self.stdlib.get(stub.id), StubItem::Class { source, .. } if source == "types") => {
        only_the_projects.then_some(false)
      }
      _ => match &module.exprs[class_expr] {
        // A builtin class, under its own name.
        Expr::Name(name)
          if BUILTIN_CLASSES.contains(&name.as_str())
            && self.scope.lookup(name).is_none()
            && !module.bound_names.contains(name) =>
        {
          only_the_projects.then_some(false)
        }
        _ => None,
      },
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
fn same_for_each(answers: impl Iterator<Item = Option<bool>>) -> Option<bool> {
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
fn known_empty(held: &Ty) -> bool {
  match held {
    Ty::Tuple(items) => items.is_empty(),
    Ty::List(elements, _) | Ty::Set(elements) => **elements == Ty::Never,
    Ty::Dict { key, .. } => **key == Ty::Never,
    _ => false,
  }
}

/// The strings `ty` may be, when each is known: a literal, or a union of literals.
fn literal_strs(ty: &Ty) -> Option<Vec<String>> {
  match ty {
    Ty::Str(Some(value)) => Some(vec![value.clone()]),
    Ty::Union(members) => members
      .iter()
      .map(|member| match member {
        Ty::Str(Some(value)) => Some(value.clone()),
        _ => None,
      })
      .collect(),
    _ => None,
  }
}
