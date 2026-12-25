//! Calling what a callee was found to be: a function, a method, a class, something of the library, one
//! of several, or something not followed.

use super::*;

impl<'m> TyCheck<'m> {
  pub(super) fn dispatch_call(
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
        match self.usage.awaited_call == Some((self.current, call_args.call)) {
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
              let because = self.last_call.skipped_because;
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
      Ty::Stub(stub) if let Some(given) = self.call_str_method(&stub, receiver, call_args) => given,
      // `threading.local()`: an object of the class it is held as, which, like `object`, takes
      // no arguments.
      Ty::Stub(stub)
        if self.library_base(&stub.name) == Some(super::super::library::Base::ThreadLocal) =>
      {
        let id = self.library_class(&stub);
        let name = self.classes[id].name.clone();
        self.instantiate(id, name, call_args)
      }
      // `super` under another name (`_super = super`), given what it is to look in: there is no
      // function whose class and object it could find by itself.
      Ty::Stub(stub) if &*stub.name == "builtins.super" => match call_args.arg_tys.as_slice() {
        [Ty::Class { id, .. }, object] => self.super_of(*id, object.clone()),
        // Where a module may give the name another meaning, this is still what it is by default.
        [] => self.super_here().unwrap_or(Ty::External),
        given => {
          for ty in given {
            self.escape(ty);
          }
          Ty::External
        }
      },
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
      // `coroutine.send(None)`, `coroutine.throw(e)`: its body runs, up to where it waits next.
      Ty::Stub(stub)
        if matches!(&*stub.name, "types.CoroutineType.send" | "types.CoroutineType.throw")
          && let Some((_, coroutine)) = receiver =>
      {
        self.escape(&coroutine.clone());
        self.call_stub(&stub, call_args)
      }
      Ty::Stub(stub) => self.call_stub(&stub, call_args),
      Ty::BoundMethod {
        receiver: self_ty,
        function,
      } => self.call_bound_method(self_ty, *function, receiver, call_args),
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
      Ty::Union(members) if members.len() > MAX_UNION_CALLEES => self.call_one_of_many(members, receiver, call_args),
      Ty::Union(members) => self.call_each(callee, members, receiver, pure, call_args),
      _ => self.call_not_followed(callee, callee_ty, receiver, pure, call_args),
    }
  }

  /// What the method does to the instance is seen by everything that refers to it.
  fn call_bound_method(
    &mut self,
    self_ty: Box<Ty>,
    function: Ty,
    receiver: &Option<(ExprId, Ty)>,
    call_args: &CallArgs<'_>,
  ) -> Ty {
    let Ty::Function { id, params, ret, dict } = function else {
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
          let because = self.last_call.skipped_because;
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

  /// A method of `str`, where the string it is called on says more than its stub: written out, or known
  /// by what it starts and ends with.
  fn call_str_method(
    &mut self,
    stub: &ty::StubRef,
    receiver: &Option<(ExprId, Ty)>,
    call_args: &CallArgs<'_>,
  ) -> Option<Ty> {
    // A method of `str` called on a string written out: what it gives, where every piece
    // is known (see `strings`).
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
      }
    {
      return Some(folded);
    }
    // `slice.indices(length)`, where the bounds and the length are known.
    if &*stub.name == "builtins.slice.indices"
      && let Some((_, held)) = receiver
      && let Some(bounds) = self.bounds_held(held)
      && let [length] = call_args.arg_tys.as_slice()
      && let Some(indices) = self.slice_indices(&bounds, length)
    {
      return Some(indices);
    }
    // `startswith` and `endswith` of a string whose start or end is known, given a string
    // written out: known where what is known of it says.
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
      }
    {
      return Some(Ty::Bool(Some(answer)));
    }
    // `"...".format(...)` with values not known: a string that starts and ends with the
    // text written out before the first field and after the last.
    if &*stub.name == "builtins.str.format"
      && let Some((_, held)) = receiver
      && !self.scope.heap.is_declared(held)
      && let Ty::Str(Some(value)) = self.load(held)
    {
      // Whatever the values give, `str.format` puts that text around them.
      let made = self.call_stub(stub, call_args);
      let plain = match self.load(&made) {
        Ty::Declared(inner) => *inner,
        other => other,
      };
      return Some(match (plain, super::super::strings::format_ends(&value)) {
        (Ty::Str(None), Some((start, end))) => Ty::str_around(start, end),
        _ => made,
      });
    }
    None
  }

  /// It may be any of several things. Each is called from the state as it is now, and what each
  /// leaves behind is joined; an error only some of them would give is not reported. Too many to
  /// follow each: it is a call to something unknown.
  fn call_one_of_many(
    &mut self,
    members: ty::Members,
    receiver: &Option<(ExprId, Ty)>,
    call_args: &CallArgs<'_>,
  ) -> Ty {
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

  /// What is called may be any of several things. Each is called from the state as it is now, and
  /// what each leaves behind is joined; an error only some of them would give is not reported.
  fn call_each(
    &mut self,
    callee: ExprId,
    members: ty::Members,
    receiver: &Option<(ExprId, Ty)>,
    pure: bool,
    call_args: &CallArgs<'_>,
  ) -> Ty {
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
      match self.budget.fuel.checked_sub(UNION_CALLEE_COST) {
        Some(left) => self.budget.fuel = left,
        None => self.budget.exhausted = true,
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

  /// Code we cannot see gets the arguments (and the object, for a method) and may do anything to
  /// them.
  fn call_not_followed(
    &mut self,
    callee: ExprId,
    callee_ty: Ty,
    receiver: &Option<(ExprId, Ty)>,
    pure: bool,
    call_args: &CallArgs<'_>,
  ) -> Ty {
    let module = self.module;
    if self.is_callable(&callee_ty) == Some(false) {
      self.error(
        Rule::NotCallable,
        format!("`{}` is not callable", self.show(&callee_ty)),
        module.span(callee),
      );
      return Ty::Error;
    }
    let declared_return = self.declared_callable_gives(&callee_ty, call_args);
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
      self.used_by_builtin(callee, call_args);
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

  /// What calling a value declared `Callable[[A, B], R]` (PEP 484) gives: a callable that takes
  /// those arguments, by position, and gives an `R`. Which one it is is not known, so it is not
  /// followed; what is said of the call rests on the annotation.
  /// A shape the checker requires of what it does not know (see `argument_shape`) is not one: only
  /// what an annotation declares is.
  fn declared_callable_gives(
    &mut self,
    callee_ty: &Ty,
    call_args: &CallArgs<'_>,
  ) -> Option<Ty> {
    let module = self.module;
    match callee_ty {
      Ty::Declared(held) if let Ty::Callable { params, ret, .. } = &**held => {
        self.relied.on_declared.set(true);
        if let Some(params) = params
          && call_args.handed.is_empty()
        {
          let takes = params.len();
          let given = call_args.args.len() + call_args.keywords.len();
          let shown = self.show(callee_ty);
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
    }
  }

  /// The builtin `callee` names uses what it is given.
  fn used_by_builtin(&mut self, callee: ExprId, call_args: &CallArgs<'_>) {
    let module = self.module;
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
        } else if super::super::library::builtins::CONTENT_USING_BUILTINS.contains(&builtin.as_str())
        {
          // What a container holds is formatted, added up or tested in turn.
          self.contents_used_through(&ty, super::super::SHOWING);
        }
      }
    }
    // An object given by keyword is used as the builtin sees fit: `print(file=out)`
    // calls `out.write`.
    for ty in call_args.keyword_tys.clone() {
      self.used_unseen(&ty);
    }
  }
}
