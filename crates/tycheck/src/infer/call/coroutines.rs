//! Coroutines: what calling an `async def` makes, and what awaiting it runs and gives.

use super::*;

impl<'m> TyCheck<'m> {
  /// What calling `function`, the coroutine function `id` or a method of it bound to its object,
  /// gives: a coroutine (3.4.2), which holds the function and the arguments. None of its body has
  /// run, and none will unless it is awaited, or handed to code that may await it.
  ///
  /// It also holds a list of its own in the store, which is empty until the coroutine is awaited
  /// or closed: it can be run once.
  pub(super) fn make_coroutine(&mut self, id: FuncId, function: Ty, call: &CallArgs<'_>) -> Ty {
    self.coroutines.made = Some((self.current, call.call, self.def(id).name.clone()));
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
  pub(in crate::infer) fn await_value(&mut self, expr: ExprId, value: Ty, in_call: bool) -> Ty {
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
    if in_call || self.following.depth > 0 {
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
  pub(super) fn run_awaited(&mut self, expr: ExprId, value: Ty) -> Ty {
    let call = CallArgs {
      call: expr,
      args: &[],
      arg_tys: Vec::new(),
      keywords: &[],
      keyword_tys: Vec::new(),
      handed: Handed::default(),
    };
    self.awaiting(expr, |this| this.dispatch_call(expr, value, &None, false, &call)).0
  }

  /// Runs `work`, which makes the call at `expr` that is awaited there: what it gives, and whether it
  /// ran the body of a coroutine function.
  pub(in crate::infer) fn awaiting<T>(&mut self, expr: ExprId, work: impl FnOnce(&mut Self) -> T) -> (T, bool) {
    let awaited = Some((self.current, expr));
    let run = |this: &mut Self| this.with(|this| &mut this.usage.awaited_followed, false, work);
    self.with(|this| &mut this.usage.awaited_call, awaited, run).0
  }

  /// A coroutine that gives `returned` when it is awaited, of a function that is not the project's.
  pub(in crate::infer) fn coroutine_of(&self, returned: Ty) -> Ty {
    match self.stub_object("types", "CoroutineType") {
      Ty::StubInstance(stub, _) => {
        Ty::StubInstance(stub, vec![Ty::External, Ty::External, returned])
      }
      made => made,
    }
  }

  /// Whether a value of type `ty` can be awaited, when that is certain either way.
  pub(super) fn is_awaitable(&self, ty: &Ty) -> Option<bool> {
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
  pub(super) fn makes_coroutines(&self, id: FuncId) -> bool {
    let def = self.def(id);
    def.is_coroutine && !def.is_decorated
  }

  /// Runs the body of `coroutine`, made with `made_with` (see [`TyCheck::make_coroutine`]), as
  /// awaiting it does.
  pub(super) fn run_coroutine(&mut self, callee: ExprId, coroutine: &Ty, made_with: &Ty, call: &CallArgs<'_>) -> Ty {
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
  pub(super) fn use_up(&mut self, used: &Ty) {
    if let Ty::Ref(used) = used {
      let once = Ty::List(Box::new(Ty::None), Some(vec![Ty::None].into()));
      self.scope.heap.store(*used, once);
    }
  }
}
