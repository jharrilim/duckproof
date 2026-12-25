//! Calls checked where nothing calls the function they are in: on the object a method is given, through
//! `super()`, of a function bound only further on, and with arguments in each other's places.

use super::*;
use crate::infer::HashSet;

/// Said of `type::swapped-arguments`.
pub(super) const SWAPPED_NOTE: &str =
  "a likely mistake: each argument is named after the parameter the other is passed as";

/// Pairs of words that name the two ends of one relation, which is often walked either way on
/// purpose: an undo passes `new_model` as `old_model`, a mirror image `target` as `source`.
pub(super) const OPPOSITES: &[(&str, &str)] = &[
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
pub(super) fn opposites(a: &str, b: &str) -> bool {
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

impl<'m> TyCheck<'m> {
  /// The method, and its class, whose object `name` holds where a call through it is being
  /// inferred: the function being defined, if `name` is its first parameter (or another name
  /// for it) and still holds what it was given; or, past nested functions and lambdas that
  /// do not bind `name` themselves, the method whose first parameter it is, if that method
  /// never binds it to anything else. Not a decorated method, which may be a `classmethod` or
  /// `staticmethod`, whose first parameter is not the object.
  pub(super) fn method_of_self(&self, name: &str) -> Option<(FuncId, ClassId)> {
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
    let implicit = super::super::IMPLICIT_CLASS_METHODS.contains(&def.name.as_str());
    // What is found here is proven, so each has to be known, not only named as one that is.
    let on_object = def.decorators.iter().all(|decorator| self.gives_object(def, *decorator));
    (on_self && on_object && !implicit).then_some((method, class))
  }

  pub(in crate::infer) fn check_self_calls(&mut self) {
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
            self.relied.note = Some(super::super::METACLASS_NOTE);
          } else if handed_on {
            self.relied.note = Some(super::super::HANDED_ON_NOTE);
          }
          self.report_written_out(id, problem);
          self.relied.note = None;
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
      let accepted = self.one_takes(&candidates, &call_args);
      if accepted {
        // What a decorator made of the method, taking anything (`def wrapper(*args,
        // **kwargs)`): what it hands the arguments on to is what takes them or not.
        if let [only] = candidates.as_slice()
          && self.takes_object_in_args(function(only))
        {
          let note = if by_metaclass {
            super::super::METACLASS_NOTE
          } else if handed_on {
            super::super::HANDED_ON_NOTE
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
        self.relied.note = Some(super::super::METACLASS_NOTE);
      } else if handed_on {
        self.relied.note = Some(super::super::HANDED_ON_NOTE);
      }
      if self.bind_args(&name, id, 1, &call_args).is_some()
        && let Some(problem) = self.late_call_problem(&candidates[0], 1, &call_args)
      {
        self.report_late_problem(&name, &candidates[0], problem);
      }
      self.relied.note = None;
    }
    (self.module, self.current) = here;
  }

  /// Whether function `id` is given the object it is called through as the first item of its
  /// `*args`, having no parameter for it: the shape of what most decorators make of a method.
  pub(super) fn takes_object_in_args(&self, id: FuncId) -> bool {
    let def = self.def(id);
    def.params.is_empty() && def.has_varargs
  }

  /// `self.method(...)`, the method `function` what a decorator made of the one the class
  /// defines: followed, given an object declared to be of `class`, and what fails in it
  /// reported where the call is. What it changes is put back.
  pub(super) fn follow_wrapper(&mut self, class: ClassId, function: &Ty, call_args: &CallArgs<'_>, note: &'static str) {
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
    let (((), failures, may_fail), _) = self.with_budget(super::super::DECLARED_CALL_BUDGET, false, |this| {
      this.as_outermost_call(|this| {
        let _ = this.call_function(&name, *id, params, Some(receiver), call_args);
      })
    });
    self.scope = saved;
    self.relied.note = Some(note);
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
    self.relied.note = None;
  }

  /// Whether `decorator`, of method `def` of the module being checked, is one that
  /// has the body given the object the method is called on (see [`Self::hands_object_on`]). An
  /// accessor of a property (`@name.setter`) is taken to be one here: see [`is_accessor`].
  pub(super) fn gives_object(&self, def: &hir::FunctionDef, decorator: ExprId) -> bool {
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
  pub(in crate::infer) fn body_given(&self, def: &hir::FunctionDef, module: usize) -> Option<BodyGiven> {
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
  pub(super) fn named_in_super(&self, callee: ExprId) -> Option<(&'m String, &'m str)> {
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
  pub(super) fn check_super_call(&mut self, call: &SelfCall<'m>) {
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
          self.relied.note = Some(super::super::METACLASS_NOTE);
        } else if family
          .iter()
          .any(|member| self.classes[*member].mro.iter().any(|base| self.classes[*base].handed_on))
        {
          self.relied.note = Some(super::super::HANDED_ON_NOTE);
        }
        self.report_written_out(id, problem);
        self.relied.note = None;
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
    let accepted = self.one_takes(&methods, &call_args);
    if accepted {
      return;
    }
    let by_metaclass = |class: &ClassId| self.classes[*class].made_by_metaclass;
    if family.iter().any(by_metaclass) {
      self.relied.note = Some(super::super::METACLASS_NOTE);
    } else if family.iter().any(|member| self.classes[*member].mro.iter().any(|base| self.classes[*base].handed_on)) {
      self.relied.note = Some(super::super::HANDED_ON_NOTE);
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
    self.relied.note = None;
  }

  /// Whether one of `methods` takes the arguments of `call`, and they suit it.
  fn one_takes(&mut self, methods: &[Ty], call: &CallArgs<'_>) -> bool {
    self.quietly(|this| methods.iter().any(|method| this.late_call_problem(method, 1, call).is_none()))
  }

  /// What stops function `candidate`, after its first `skip` parameters (a method's `self`),
  /// taking a call checked once the module has run: an argument that does not provide what
  /// the function requires of it on every path. Also something, with nothing to say, if the
  /// arguments do not fit the parameters at all; `bind_args` reports that.
  pub(super) fn late_call_problem(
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
        missing: Vec::new(),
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
      self.relied.on_stub.set(false);
      self.relied.on_element.set(false);
      self.relied.on_some.set(false);
      let violation = self.constraint_violation(arg_ty, constraint);
      let on_some = self.relied.on_some.replace(false);
      let on_stub = self.relied.on_stub.replace(false);
      let on_element = self.relied.on_element.replace(false) && !self.written_with_element(*arg);
      if on_stub && param.annotation.is_some() {
        continue;
      }
      let note = if generator {
        Some((GENERATOR_NOTE, false))
      } else if self.functions[*id].stub_constrained.contains(&param.name) {
        Some((super::super::STUB_SIGNATURE_NOTE, true))
      } else if on_stub {
        Some((super::super::STUB_CLASS_NOTE, true))
      } else if on_element {
        Some((ELEMENT_NOTE, false))
      } else if on_some {
        Some((SOME_NOTE, false))
      } else {
        None
      };
      if let Some(reason) = violation {
        return Some(LateProblem {
          arg: *arg,
          arg_ty: arg_ty.clone(),
          param: index + skip,
          reason: reason.reason,
          missing: reason.missing,
          note,
        });
      }
    }
    None
  }

  /// Reports `problem`, found by [`Self::late_call_problem`] in a call to `candidate`.
  pub(super) fn report_late_problem(&mut self, name: &str, candidate: &Ty, problem: LateProblem) {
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
    let places = self.trace_need(*id, problem.param, &problem.missing);
    let diagnostic = match places.is_empty() {
      false => self.with_places(diagnostic, places),
      true => {
        let label = format!("`{name}` requires `{}` to be `{}`", param.name, params[problem.param].1);
        diagnostic.with_label_in(self.file_of(*id), param.span, label)
      }
    };
    self.report(diagnostic);
  }

  /// A call of a function of the project that unpacks something not known (`f(*args, key=1)`),
  /// checked for what fails however many items that passes and whatever keys (6.3.4): a
  /// keyword written out that names no parameter, where the function takes no `**kwargs`, and
  /// more positional arguments written out than it takes, where it takes no `*args`.
  pub(super) fn check_written_out(&mut self, callee_ty: &Ty, callee_relied: bool, call: ExprId, spread: &hir::Spread) {
    // Whether it fits rests on an annotation only if finding the function did.
    let (callee_ty, declared) = callee_ty.undeclared();
    let check = |this: &mut Self| this.check_written_out_to(callee_ty, call, spread);
    let ((), relied) = self.with(|this| this.relied.on_declared.get_mut(), callee_relied || declared, check);
    if relied {
      self.relied.on_declared.set(true);
    }
  }

  pub(super) fn check_written_out_to(&mut self, callee_ty: &Ty, call: ExprId, spread: &hir::Spread) {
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
  pub(super) fn queue_written_out(&mut self, call: ExprId, callee: ExprId, spread: &'m hir::Spread) {
    let module = self.module;
    let (called, above) = match self.named_in_super(callee) {
      Some(named) => (Some(named), true),
      None => match &module.exprs[callee] {
        Expr::Attribute { object, attr } if !super::super::is_dunder(attr) => match &module.exprs[*object] {
          Expr::Name(name) => (Some((name, attr.as_str())), false),
          _ => (None, false),
        },
        _ => (None, false),
      },
    };
    if let Some((name, attr)) = called
      && self.following.depth == 0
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
  pub(super) fn written_out_problem(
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

  pub(super) fn report_written_out(&mut self, func: FuncId, (rule, message, at): (Rule, String, ExprId)) {
    let def = self.def(func);
    let span = self.module.span(at);
    self.report(Diagnostic::new(rule, message, span).with_label_in(self.file_of(func), def.name_span, "defined here"));
  }

  /// Notes call `callee(args)`, whose callee is not known here, to be checked once every
  /// class and module is: `self.method(...)` in a method checked on its own, or in a function
  /// nested in one, and a function the module defines further down.
  pub(super) fn note_late_call(
    &mut self,
    call: ExprId,
    callee: ExprId,
    args: &'m [ExprId],
    arg_tys: Vec<Ty>,
    keywords: &'m [(String, ExprId)],
    keyword_tys: Vec<Ty>,
  ) {
    if self.following.depth > 0 || self.quiet > 0 {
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
      .raising
      .catching
      .iter()
      .any(|frame| frame.catches.catches(Rule::Arity));
    let constraint_caught = self
      .raising
      .catching
      .iter()
      .any(|frame| frame.catches.catches(Rule::DuckConstraint));
    self.late_calls.push(LateCall {
      module: self.current,
      call,
      callee,
      owner: self.outermost_function(),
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
  pub(in crate::infer) fn check_late_calls(&mut self) {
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
      self.relied.on_declared.set(false);
      self.relied.callee = false;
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
    self.relied.on_declared.set(false);
    self.relied.callee = false;
  }

  fn outermost_function(&self) -> Option<FuncId> {
    self.fn_stack.iter().find_map(|ctx| ctx.func)
  }

  /// The name bound only further on that `expr` starts from, by calls, attributes and local names given
  /// what one of those gives; `through` is given those.
  fn starts_from_later(&self, expr: ExprId, through: &mut Vec<(String, ExprId)>) -> bool {
    match &self.module.exprs[expr] {
      Expr::Attribute { object, .. } => self.starts_from_later(*object, through),
      Expr::Call { callee, .. } => self.starts_from_later(*callee, through),
      Expr::Name(name) if self.scope.lookup(name).is_none() => self.module.bound_names.contains(name),
      Expr::Name(name) => {
        let late = self.fn_stack.last().and_then(|ctx| ctx.late.iter().rev().find(|(given, _)| given == name));
        late.is_some_and(|late| {
          through.push(late.clone());
          true
        })
      }
      _ => false,
    }
  }

  /// Whether a body is being gone through as it is defined, so that names may be bound by the time it runs.
  fn in_a_definition(&self) -> bool {
    self.following.depth == 0
      && self.quiet == 0
      && self.speculating == 0
      && !self.declared.now
      && self.fn_stack.last().is_some_and(|ctx| ctx.func.is_some())
  }

  /// Notes that the local name `name` is given `value`, where that comes of a name bound only further on.
  pub(in crate::infer) fn note_late_value(&mut self, name: &str, value: ExprId) {
    if self.in_a_definition()
      && self.starts_from_later(value, &mut Vec::new())
      && let Some(ctx) = self.fn_stack.last_mut()
      && !ctx.late.iter().any(|(given, by)| given == name && *by == value)
    {
      ctx.late.push((name.to_string(), value));
    }
  }

  /// Naming and binding (4.2.2): a body looks a global name up when it runs, by which time the module has
  /// bound what it binds further on. Where the body is gone through as it is defined, nothing is known of
  /// such a name: what is read of it is noted, and looked up once every module has run
  /// ([`TyCheck::late_suspects`]).
  pub(in crate::infer) fn note_late_read(&mut self, object: ExprId, attr: Option<&str>) {
    let mut through = Vec::new();
    if self.in_a_definition()
      && self.starts_from_later(object, &mut through)
      && let Some(owner) = self.outermost_function()
    {
      let read = LateRead {
        module: self.current,
        owner,
        object,
        attr: attr.map(str::to_string),
        through,
      };
      if self.late_reads.last() != Some(&read) {
        self.late_reads.push(read);
      }
    }
  }

  /// What `expr`, in a late read, comes to now that every module has run, as far as that is told by what it
  /// starts from: an object made by calling a class is one of the class, no more.
  fn late_value(&self, read: &LateRead, expr: ExprId) -> Option<Ty> {
    let module = &self.modules[read.module];
    match &module.exprs[expr] {
      Expr::Name(name) => match read.through.iter().find(|(given, _)| given == name) {
        // Given by what the name itself held (`q = q.next()`): no end to it.
        Some((_, value)) if *value != expr => {
          let rest = read.through.iter().filter(|(given, _)| given != name).cloned().collect();
          self.late_value(&LateRead { through: rest, ..read.clone() }, *value)
        }
        Some(_) => None,
        None if module.rebound_names.contains(name) => None,
        None => self.scope.module_variable(read.module, name).cloned(),
      },
      Expr::Attribute { object, attr } => {
        let object = self.late_value(read, *object)?;
        match &object {
          Ty::Instance { class, .. } => self.class_attribute(*class, attr).cloned(),
          object => self.lookup_attribute(object, attr),
        }
      }
      Expr::Call { callee, .. } => match self.late_value(read, *callee)? {
        class @ (Ty::Class { .. } | Ty::Stub(_)) => Some(self.object_declared_of(&class)),
        Ty::Function { id, ret, .. } if !self.def(id).is_deferred => Some((*ret).clone()),
        Ty::BoundMethod { function, .. } => match &*function {
          Ty::Function { id, ret, .. } if !self.def(*id).is_deferred => Some((**ret).clone()),
          _ => None,
        },
        _ => None,
      },
      _ => None,
    }
  }

  /// Whether what a late read is of may lack the attribute. Going through the body again tells.
  fn may_fail_late(&self, read: &LateRead) -> bool {
    let Some(object) = self.late_value(read, read.object).filter(|object| !object.says_nothing()) else {
      return false;
    };
    let Some(attr) = &read.attr else {
      return true;
    };
    match self.load(&object) {
      Ty::Instance { class, attrs, .. } => {
        !attrs.contains_key(attr.as_str())
          && self.class_attribute(class, attr).is_none()
          && !self.classes[class].reads_hooked
          && !self.set_in_a_method(class, attr)
      }
      Ty::Module(name) if self.index.module(&name).is_none() => self.stdlib.lacks(&name, attr),
      Ty::Module(_) | Ty::Class { .. } => self.lookup_attribute(&object, attr).is_none(),
      _ => self.stub_lacks(&object, attr).is_some(),
    }
  }

  /// Whether what a class bound only further on is called with may not be what it takes.
  fn may_refuse_late(&mut self, call: &LateCall<'m>) -> bool {
    let LateCallee::Global(name) = &call.callee else {
      return false;
    };
    // A handler is there for it.
    if call.caught {
      return false;
    }
    let module = &self.modules[call.module];
    let Some(Ty::Class { id: class, .. }) = self.scope.module_variable(call.module, name) else {
      return false;
    };
    if module.rebound_names.contains(name) {
      return false;
    }
    let init @ Ty::Function { id, .. } = &(match self.class_attribute(*class, "__init__") {
      Some(init) => init.clone(),
      None => return !call.args.is_empty() || !call.keywords.is_empty(),
    }) else {
      return false;
    };
    let call_args = CallArgs {
      call: call.call,
      args: call.args,
      arg_tys: call.arg_tys.clone(),
      keywords: call.keywords,
      keyword_tys: call.keyword_tys.clone(),
      handed: Handed::default(),
    };
    (self.module, self.current) = (module, call.module);
    let id = *id;
    self.quietly(|this| {
      this.bind_args("__init__", id, 1, &call_args).is_none()
        || !call.constraint_caught && this.late_call_problem(init, 1, &call_args).is_some()
    })
  }

  /// The functions whose bodies, gone through as they were defined, use a name bound only further on in a
  /// way that what it holds in the end may not allow: each is to be gone through again. A body that uses it
  /// as it may be used says nothing new.
  pub(in crate::infer) fn late_suspects(&mut self) -> HashSet<FuncId> {
    let here = (self.module, self.current);
    let reads = std::mem::take(&mut self.late_reads);
    let mut suspects: HashSet<FuncId> = HashSet::default();
    for read in &reads {
      if !suspects.contains(&read.owner) && self.may_fail_late(read) {
        suspects.insert(read.owner);
      }
    }
    let calls = std::mem::take(&mut self.late_calls);
    for call in &calls {
      if let Some(owner) = call.owner
        && !suspects.contains(&owner)
        && self.may_refuse_late(call)
      {
        suspects.insert(owner);
      }
    }
    self.late_calls = calls;
    (self.module, self.current) = here;
    self.relied.on_declared.set(false);
    self.relied.callee = false;
    suspects
  }

  /// Two positional arguments of a call each named after the parameter the other is passed
  /// as: `f(sigspec, func)` for `def f(func, sigspec)`. Likely a mistake, though nothing goes
  /// wrong that can be shown: a warning. `positional` is each parameter given a positional
  /// argument, with the argument.
  pub(super) fn check_swapped(&mut self, callee_name: &str, positional: &[(&str, ExprId)]) {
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
