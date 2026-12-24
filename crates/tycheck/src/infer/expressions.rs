//! What names, subscriptions, generators and the forms of a call give, before what is called is known
//! (6.2 to 6.4).

use super::*;

impl<'m> TyCheck<'m> {
  /// A generator expression held in `name` until here, where it is gone through, or handed on to be
  /// (6.2.8): it runs here, if at all.
  pub(super) fn held_generator_run(&mut self, name: &str, id: ExprId) -> Ty {
    let module = self.module;
    self.check_bound(name, id, "read");
    let key = (self.current, self.scope.current_frame().activation, module.span(id));
    let (comprehension, first) = self.held_generators.remove(&key).expect("held, checked above");
    let now = self.usage.consumed_now == Some(self.here(id));
    if now {
      self.usage.consumed_now = None;
    }
    let into_dict = now && self.usage.pairs_wanted.take() == Some(self.here(id));
    let stops_when = match self.usage.stops_when {
      Some((handed, truthy)) if now && handed == self.here(id) => {
        self.usage.stops_when = None;
        Some(truthy)
      }
      _ => None,
    };
    self.comprehension_from(comprehension, first, now, into_dict, stops_when)
  }

  /// What a name holds where it is read (4.2.2).
  pub(super) fn infer_name(&mut self, name: &String, id: ExprId) -> Ty {
    let module = self.module;
    self.check_bound(name, id, "read");
    match self.scope.lookup(name) {
      Some(held) => held.clone(),
      // A builtin class, as a value (`basestring = str`, `defaultdict(list)`): the class
      // its stub declares.
      None if call::BUILTIN_CLASSES.contains(&name.as_str())
        && !module.bound_names.contains(name) =>
      {
        self
          .stdlib
          .class_named("builtins", name)
          .map(|class| self.stdlib.value(class))
          .unwrap_or(Ty::External)
      }
      // Python 2's `basestring`, the class `str` and `unicode` both inherit from: for what
      // a value is an instance of, `str`, since a string of either kind is one and nothing
      // else is. (Not `unicode`, which a Python 2 `str` is not an instance of, nor `long`,
      // which a small `int` is not.)
      None if name == "basestring" && !module.bound_names.contains(name) => self
        .stdlib
        .class_named("builtins", "str")
        .map(|class| self.stdlib.value(class))
        .unwrap_or(Ty::External),
      // Any other class the builtins module defines (4.2.2): `object`, `BaseException`
      // and the exceptions, `property`. Python 2's names that its stub lacks stay unknown.
      None if !module.bound_names.contains(name)
        && let Some(class) = self.stdlib.class_named("builtins", name) =>
      {
        self.stdlib.value(class)
      }
      // A name that resolves nowhere is checked on its own (`name::undefined`).
      None => Ty::External,
    }
  }

  /// A call whose arguments are each written out (6.3.4).
  pub(super) fn infer_written_call(
    &mut self,
    id: ExprId,
    callee: ExprId,
    args: &'m [ExprId],
    keywords: &'m [(String, ExprId)],
  ) -> Ty {
    let module = self.module;
    if let (Expr::Attribute { object, attr }, [arg]) = (&module.exprs[callee], args)
      && attr == "join"
      && matches!(module.exprs[*object], Expr::Str(_))
    {
      self.runs_through(*arg);
    }
    // A generator it makes is gone through at once, by the builtin it is handed to.
    let now = self.usage.consumed_now.take() == Some(self.here(id));
    let call = |this: &mut Self| this.infer_call(id, callee, args, keywords, None);
    self.with(|this| &mut this.usage.generator_now, now, call).0
  }

  /// A call given `*args` or `**kwargs` somewhere, laid out as they come (see `hir::Spread`).
  pub(super) fn infer_spread_call(
    &mut self,
    id: ExprId,
    callee: ExprId,
    values: &'m [ExprId],
    spread: &'m hir::Spread,
  ) -> Ty {
    let unpacked = Some(call::Unpacked::Spread(spread, values));
    let call = |this: &mut Self| this.infer_call(id, callee, &spread.args, &spread.keywords, unpacked);
    self.with(|this| &mut this.usage.generator_now, false, call).0
  }

  /// A call that hands on what its function was given, as `*args` and `**kwargs`: with what that is,
  /// if it is known, and otherwise not modelled.
  pub(super) fn infer_forwarding_call(
    &mut self,
    call: ExprId,
    star: bool,
    double_star: bool,
    sequence: Option<&[String]>,
    mapping: Option<&[String]>,
    fallback: ExprId,
  ) -> Ty {
    let module = self.module;
    // What the function was given, if it runs for a call that is followed: handed on as
    // it was given. And the keys of a dict unpacked, if they are known. Otherwise the
    // call is not modelled.
    let given = match (star || double_star, self.fn_stack.last()) {
      (false, _) => Some(call::Handed::default()),
      (true, ctx) => ctx.and_then(|ctx| ctx.given.clone()),
    };
    let unpacked = match mapping {
      Some(name) => self.held_at(name).and_then(|held| self.keywords_passed(&held)),
      None => Some((Vec::new(), Vec::new())),
    };
    let items = match sequence {
      Some(name) => self.items_held(name),
      None => Some((Vec::new(), None)),
    };
    match (given, items, unpacked, &module.exprs[call]) {
      (
        Some(given),
        Some((items, rest)),
        Some((certain, mut maybe_keywords)),
        Expr::Call {
          callee,
          args,
          keywords,
        },
      ) => {
        // What is unpacked is read, as any other name is.
        if let Expr::UnpackingCall { spread, .. } = &module.exprs[fallback] {
          let starred = spread.rest.iter().filter(|(_, starred)| *starred).map(|(value, _)| *value);
          for value in starred.chain(spread.mappings.iter().map(|(_, value)| *value)) {
            let root = match &module.exprs[value] {
              Expr::Attribute { object, .. } => *object,
              _ => value,
            };
            if let Expr::Name(name) = &module.exprs[root] {
              self.check_bound(name, root, "read");
            }
          }
        }
        if double_star {
          maybe_keywords.extend(given.maybe_keywords);
        }
        let (positional, rest) = if star {
          (given.positional, given.rest)
        } else {
          (items, rest)
        };
        let handed = call::Handed {
          positional,
          rest,
          keywords: if double_star {
            given.keywords.into_iter().chain(certain).collect()
          } else {
            certain
          },
          maybe_keywords,
        };
        let unpacked = Some(call::Unpacked::Handed(handed, fallback));
        let make = |this: &mut Self| this.infer_call(call, *callee, args, keywords, unpacked);
        self.with(|this| &mut this.usage.generator_now, false, make).0
      }
      _ => self.infer_expr(fallback),
    }
  }

  /// `object[index]` (6.3.2).
  pub(super) fn infer_subscription(&mut self, id: ExprId, object: ExprId, index: ExprId) -> Ty {
    let module = self.module;
    let object_ty = self.read_only(object);
    // A key whose value is not known picks nothing: what comes out is anything the
    // collection holds, which does not rest on what the key was declared to be.
    let (index_ty, index_relied) = self.relying_apart(|this| this.infer_expr(index));
    if index_relied && index_ty.undeclared().0.has_value() {
      self.relied.on_declared.set(true);
    }
    self.require_dunder(object, "__getitem__");
    // `sys.modules[__name__]`: the module itself, where that is known.
    if self.is_sys_modules(object)
      && let Some(module) = self.module_out_of_sys(index, &index_ty)
    {
      return module;
    }
    if self.has_item_method(&object_ty, "__getitem__") == Some(false) {
      let message = format!("`{}` is not subscriptable", self.show(&object_ty));
      self.error(Rule::NotSubscriptable, message, module.span(id));
      return Ty::Error;
    }
    self.infer_subscript(&object_ty, &index_ty, module.span(id))
  }

  /// `await f(x)`: a coroutine function of the project called there runs then, and what it returns is
  /// what the `await` gives.
  pub(super) fn infer_awaited_call(&mut self, value: ExprId) -> Ty {
    let (ty, followed) = self.awaiting(value, |this| this.infer_expr(value));
    match followed || ty == Ty::Never {
      true => ty,
      false => self.await_value(value, ty, false),
    }
  }

  /// `yield` and `yield from` (6.2.9): what the generator gives there is kept, and what is sent back in
  /// is not followed.
  pub(super) fn infer_suspend(&mut self, kind: hir::SuspendKind, value: Option<ExprId>) -> Ty {
    if let (hir::SuspendKind::YieldFrom, Some(value)) = (kind, value) {
      self.runs_through(value);
    }
    let given = value.map(|value| self.infer_expr(value));
    let yielded = match kind {
      hir::SuspendKind::Yield => Some(given.unwrap_or(Ty::None)),
      // Everything the other one gives.
      hir::SuspendKind::YieldFrom => {
        Some(given.map_or(Ty::External, |ty| self.elements_of(&ty)))
      }
      hir::SuspendKind::Await => None,
    };
    // As it is now: what it holds may be changed before the body goes on.
    let yielded = yielded.map(|given| {
      let yielded = self.scope.heap.detach(&given);
      self.others_run(&given);
      yielded
    });
    if let (Some(yielded), Some(ctx)) = (yielded, self.fn_stack.last_mut()) {
      ctx.yields = Some(match &ctx.yields {
        Some(earlier) => earlier.join(&yielded),
        None => yielded,
      });
    }
    // What is sent back in is not followed.
    Ty::External
  }

  /// The body stops here, handing out `given`, and goes on when it is asked to (6.2.9). What ran in
  /// between may have changed any object it could reach: `given`, the arguments and what the functions
  /// around it hold, but not what only the names of the body do.
  fn others_run(&mut self, given: &Ty) {
    let Some(func) = self.fn_stack.last().and_then(|ctx| ctx.func) else {
      return;
    };
    let def = self.def(func);
    let argument = |name: &str| {
      def.params.iter().any(|param| param.name == name)
        || def.vararg.as_deref() == Some(name)
        || def.kwarg.as_deref() == Some(name)
    };
    let (mut own, mut arguments) = (Vec::new(), Vec::new());
    for (name, held) in &self.scope.current_frame().vars {
      match argument(name) {
        true => arguments.push(held.clone()),
        false => own.push(held.clone()),
      }
    }
    let heap = &self.scope.heap;
    let mut changed = heap.reached_whole(&arguments);
    // Of what is given, what the body has no name for is nothing to it from here on. A function given
    // may change what the names it uses hold.
    let mut given_away = heap.reached_whole(std::slice::from_ref(given));
    let handed = !heap.functions(given).is_empty();
    if handed || !given_away.is_empty() {
      let own = heap.reached_whole(&own);
      match handed {
        true => given_away = own,
        false => given_away.retain(|id, _| own.contains_key(id)),
      }
      changed.extend(given_away);
    }
    let mut changed: Vec<_> = changed.into_values().collect();
    changed.sort_unstable_by_key(|object| object.id);
    self.scope.heap.may_have_changed(changed);
  }

  /// A comprehension or generator expression where it is written (6.2.4, 6.2.8), gone through at once if
  /// what it is handed to does so.
  pub(super) fn infer_comprehension_here(
    &mut self,
    id: ExprId,
    comprehension: &'m hir::Comprehension,
  ) -> Ty {
    let here = self.here(id);
    let now = self.usage.consumed_now.take() == Some(self.here(id));
    let into_dict = now && self.usage.pairs_wanted.take() == Some(self.here(id));
    let stops_when = self
      .usage
      .stops_when
      .take()
      .filter(|(handed, _)| now && *handed == here)
      .map(|(_, truthy)| truthy);
    if (now || comprehension.kind != hir::ComprehensionKind::Generator)
      && stops_when.is_none()
      && let Some(first) = comprehension.clauses.first()
    {
      self.runs_through(first.iter);
    }
    self.infer_comprehension(comprehension, now, into_dict, stops_when)
  }
}
