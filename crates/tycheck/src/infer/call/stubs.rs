//! Calls of what typeshed's stubs describe: which of its signatures the arguments fit, and what that
//! gives.

use super::*;

/// Those of [`GO_THROUGH_NOW`] that look at a count they are given before they ask for the iterator.
pub(super) const COUNT_FIRST: &[&str] = &[
  "collections.deque",
  "itertools.combinations",
  "itertools.combinations_with_replacement",
  "itertools.islice",
  "itertools.tee",
];

/// The methods of a set that go through each argument they are given.
pub(super) const SET_METHODS_OF_ITERABLES: &[&str] = &[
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
pub(super) const MAKE_NEW: &[&str] = &[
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
pub(super) fn without_type_arguments(ty: &Ty) -> Ty {
  match ty {
    Ty::StubInstance(stub, _) => Ty::StubInstance(stub.clone(), Vec::new()),
    Ty::Union(members) => Ty::union(members.iter().map(without_type_arguments)),
    other => other.clone(),
  }
}

/// What a stub function's parameter declares, as an argument it is given is checked against.
#[derive(Clone)]
pub(super) struct StubParam {
  ty: Ty,
  /// Where it may be any of several, each of them: that one is not known leaves `ty` unknown, and
  /// an argument of another fits all the same.
  alternatives: Vec<Ty>,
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
      alternatives: Vec::new(),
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
pub(super) fn stub_binding(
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

/// Whether every signature that takes a call declares the argument at `position` to be something gone
/// through.
fn iterated_at(declared: &[Vec<StubParam>], position: usize) -> bool {
  declared
    .iter()
    .all(|per_argument| matches!(per_argument[position].ty, Ty::Iterable(_) | Ty::Iterator(_)))
}

impl<'m> TyCheck<'m> {
  /// The signatures of method `attr` of the standard library class the value `id` stands for, each
  /// with how many of its parameters come before the arguments, and what it is called.
  pub(super) fn stub_method(&self, id: u32, attr: &str) -> Option<(String, Signatures)> {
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

  /// Reports that no signature typeshed gives `name` takes the call at `span`. Those of a builtin
  /// function or method are what the Library Reference says it takes, on every version of Python 3:
  /// the call raises. Any other may take more than its stub says.
  pub(super) fn report_stub_rejects(&mut self, name: &str, rule: Rule, reason: &str, span: TextRange) {
    let message = format!("`{name}` cannot be called this way: {reason}");
    // `builtins.len`, `builtins.list.append`: not a class, which may be called in more ways.
    let function = name.strip_prefix("builtins.").is_some_and(|name| {
      let class = name.split('.').next().unwrap_or(name);
      name.contains('.') || self.stdlib.class_named("builtins", class).is_none()
    });
    self.report(match function && !PY2_TAKES_MORE.contains(&name) {
      true => Diagnostic::new(rule, message, span),
      false => Diagnostic::new(Rule::MaybeArity, message, span).with_types_note(super::super::STUB_SIGNATURE_NOTE),
    });
  }

  /// Why calling builtin function `name`, or method `name` of every builtin value `object` may be,
  /// with `positional` arguments by position and `keywords`, raises: by what name it is known, and
  /// what is wrong. `None` where it may take the call, or what it is is not known.
  pub(super) fn builtin_rejects(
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
        Ty::Set(kind, ..) => kind.name(),
        Ty::Dict { .. } => "dict",
        Ty::Tuple(_) | Ty::TupleOf(_) => "tuple",
        Ty::Int(_) => "int",
        Ty::Float(_) => "float",
        Ty::Bool(_) => "bool",
        Ty::Ref(ObjectRef { kind, .. }) => match kind {
          ObjectKind::List => "list",
          ObjectKind::Set(kind) => kind.name(),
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
  pub(super) fn builtin_signature(&self, class: Option<&str>, name: &str) -> Option<Signatures> {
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
  pub(super) fn builtin_call_rejected(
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

  pub(super) fn call_stub(&mut self, stub: &crate::ty::StubRef, call: &CallArgs<'_>) -> Ty {
    // `sys.exc_info()` while an `except` handler runs, there or in what it calls: the exception
    // it handles, its class and its traceback, none of them `None` (Library Reference,
    // `sys.exc_info`).
    if &*stub.name == "sys.exc_info" && self.raising.handling > self.scope.handling_floor {
      let floor = std::mem::replace(&mut self.scope.handling_floor, self.raising.handling);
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
    if let Some(given) = self.call_followed_in_library(stub, call) {
      return given;
    }
    if super::super::library::importlib::IMPORT_BY_NAME.contains(&&*stub.name) {
      self.note_import_by_name(stub, call);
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
    if self.value_refused(&stub.name, call) {
      return Ty::Error;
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
            let alternatives = match &declared.0 {
              hir::Annotation::Union(members) => {
                members.iter().map(|member| self.resolve_at(None, member)).collect()
              }
              _ => Vec::new(),
            };
            per_argument[*position] = StubParam {
              ty: self.resolve_at(None, &declared.0),
              alternatives,
              name: param.name.clone(),
              written: annotation.to_string(),
              rejects_none: declared.1,
            };
          }
        }
        per_argument
      })
      .collect();
    // An argument every signature that takes the call declares it does not fit.
    let rejected = declared.iter().all(|per_argument| {
      per_argument
        .iter()
        .zip(&arguments)
        .any(|(param, (_, ty))| self.misfits(param, ty))
    });
    // The signatures that say what it returns: the first the arguments fit (PEP 484), where which that
    // is can be told, and otherwise every one that may take the call.
    let fitting: Vec<usize> = (0..accepted.len())
      .filter(|at| !declared[*at].iter().zip(&arguments).any(|(param, (_, ty))| self.misfits(param, ty)))
      .collect();
    let told = |at: usize| {
      arguments.iter().enumerate().all(|(position, (_, ty))| {
        let param = &declared[at][position];
        fitting.iter().all(|other| declared[*other][position].written == param.written)
          || self.fits(ty, &param.ty) == Some(true)
          || param.alternatives.iter().any(|one| self.fits(ty, one) == Some(true))
      })
    };
    let taking: Vec<usize> = match fitting.first() {
      Some(first) if told(*first) => vec![*first],
      Some(_) => fitting,
      None => (0..accepted.len()).collect(),
    };
    // Where a count is looked at first, one that will not do raises something else (`ValueError`), or
    // ends it there (`tee(items, 0)`).
    let counted = |(position, (_, ty)): (usize, &(ExprId, Ty))| {
      iterated_at(&declared, position) || matches!(ty, Ty::None | Ty::Int(Some(1..=0x7fff_ffff)))
    };
    let goes_through = GO_THROUGH_NOW.contains(&name.as_str())
      && (!COUNT_FIRST.contains(&name.as_str()) || arguments.iter().enumerate().all(counted));
    if goes_through && !py2_only {
      for (position, (expr, ty)) in arguments.iter().enumerate() {
        if iterated_at(&declared, position) && self.has_no_iterator(ty) {
          self.cannot_go_through(*expr, ty);
          self.escape_args(call);
          return Ty::Never;
        }
      }
    }
    if rejected && !py2_only {
      self.report_misfit(&name, &arguments, &declared);
    }
    self.constrain_params_by_stub(&name, &arguments, &declared, goes_through);
    if !is_class
      && let Some(given) = self.class_given_back(&accepted, skip, &source, &arguments)
    {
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
      self.coroutines.made = Some((self.current, call.call, called));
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

  /// Functions of the standard library that run, import or make something of what they are given,
  /// and are followed as they do.
  fn call_followed_in_library(
    &mut self,
    stub: &crate::ty::StubRef,
    call: &CallArgs<'_>,
  ) -> Option<Ty> {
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
      return Some(Ty::Bool(Some(written)));
    }
    // `asyncio.run(main())` runs the coroutine to its end, and gives what it returns.
    if &*stub.name == "asyncio.runners.run"
      && call.handed.is_empty()
      && let ([expr], [coroutine]) = (call.args, call.arg_tys.as_slice())
      && coroutine.is_coroutine()
    {
      return Some(self.await_value(*expr, coroutine.clone(), true));
    }
    // `importlib.import_module("a.b")`, the name known: the module, imported as `import a.b`
    // imports it, `package` resolving a relative name.
    if &*stub.name == "importlib.import_module"
      && call.handed.is_empty()
      && let Some(first) = call.arg_tys.first()
      && let Some([name]) = super::super::call::literal_strs(first).as_deref()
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
        return Some(module);
      }
    }
    // `functools.partial(func, *args, **keywords)`: calling what it makes calls `func` with
    // these first (Library Reference, `functools.partial`).
    if &*stub.name == "functools.partial"
      && let Some(made) = make_partial(stub, call)
    {
      return Some(made);
    }
    None
  }

  /// Imports a module by a name worked out: which that reaches is run here, or, in a body checked
  /// where it is defined, where the function runs.
  fn note_import_by_name(&mut self, stub: &crate::ty::StubRef, call: &CallArgs<'_>) {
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
        let reaches = self.imports.by_name_in_body.entry(func).or_insert_with(|| reach.clone());
        *reaches = match (reaches.take(), reach) {
          (Some(mine), Some(more)) => Some(std::rc::Rc::new(mine.union(&more).copied().collect())),
          _ => None,
        };
      }
      None => self.imported_by_name(&reach),
    }
    self.may_raise_import();
  }

  /// Whether `ty` is certainly not of the type `param` is declared: `None`, or a value that is `None` on
  /// some path, counts against one that leaves it out.
  fn misfits(&self, param: &StubParam, ty: &Ty) -> bool {
    let may_be_none = || match self.load(ty.undeclared().0) {
      Ty::None => true,
      Ty::Union(members) => members
        .iter()
        .any(|member| matches!(self.load(member.undeclared().0), Ty::None)),
      _ => false,
    };
    self.fits(ty, &param.ty) == Some(false) || (param.rejects_none && may_be_none())
  }

  /// Reports the first argument that is not of the type its parameter is declared to be.
  fn report_misfit(&mut self, name: &str, arguments: &[(ExprId, Ty)], declared: &[Vec<StubParam>]) {
    let first = declared[0]
      .iter()
      .zip(arguments)
      .find(|(param, (_, ty))| self.misfits(param, ty))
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
          .with_types_note(super::super::STUB_SIGNATURE_NOTE),
      );
    }
  }

  /// A parameter of the function being defined, passed where every signature needs something it can
  /// iterate over or call: the function needs it too, as far as the stub is right.
  fn constrain_params_by_stub(
    &mut self,
    name: &str,
    arguments: &[(ExprId, Ty)],
    declared: &[Vec<StubParam>],
    goes_through: bool,
  ) {
    // A builtin function is gone through as `constrain_builtin_args` says; a method of a builtin
    // value that takes in every item does so to the end.
    let builtin_function = name.strip_prefix("builtins.").is_some_and(|rest| !rest.contains('.'));
    let to_the_end = name.starts_with("builtins.")
      && matches!(hir::last(name), "join" | "extend" | "update" | "writelines" | "union" | "difference" | "intersection");
    for (position, (expr, _)) in arguments.iter().enumerate() {
      let Expr::Name(param) = &self.module.exprs[*expr] else {
        continue;
      };
      let iterated = iterated_at(declared, position);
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
        let placed = self.scope.constrain_param_elements(param, &Ty::External);
        if placed {
          self.note_use(*expr, Need::Iterate);
        }
        placed && !goes_through
      } else if each(|ty| matches!(ty, Ty::Callable { .. })) {
        let callable = Ty::Callable {
          params: None,
          keywords: Vec::new(),
          ret: Box::new(Ty::External),
        };
        if self.scope.constrain_param_as(param, CALL, callable) {
          self.note_use(*expr, Need::Callable);
        }
        true
      } else {
        false
      };
      if required && let Some(ctx) = self.fn_stack.last_mut() {
        ctx.stub_constrained.insert(param.clone());
      }
    }
  }

  /// What is given back by a function declared to give back the class it is handed (`(cls: type[_T])
  /// -> type[_T]`, as `functools.total_ordering` is, or `(f: _T) -> _T`, as `typing.final`,
  /// `enum.unique` and `typing.runtime_checkable` are, handed a class): that class, a class of the
  /// project's, not handed on. What those add to it is dunders (the comparisons `total_ordering`
  /// writes), which reads and operators already take a class may have. Everything else handed to it
  /// is handed on.
  fn class_given_back(
    &mut self,
    accepted: &[(&hir::FunctionDef, &Vec<Option<usize>>)],
    skip: usize,
    source: &str,
    arguments: &[(ExprId, Ty)],
  ) -> Option<Ty> {
    let gives_back: Option<Vec<usize>> = accepted
      .iter()
      .map(|(def, binding)| {
        let returns = def.returns.as_ref()?.to_string();
        let var = match returns.strip_prefix("type[") {
          Some(inner) => inner.strip_suffix(']')?,
          None => returns.as_str(),
        };
        if !self.stdlib.is_type_var(source, var, 0) {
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
    if let Some(positions) = gives_back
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
      return Some(given);
    }
    None
  }
}
