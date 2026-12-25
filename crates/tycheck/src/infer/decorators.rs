//! What a decorator makes of a method (8.7): it is called with the function, and the name holds what
//! it gives back. Reading that from an object calls it with the object, or, for a property, calls its
//! getter with the object (3.3.2.2). Where that hands the object on to the function, the body has the
//! object as its first argument, as it would with no decorator.

use hir::{AssignTarget, Expr, ExprId, FunctionDef, Stmt};
use la_arena::Arena;

use super::TyCheck;
use crate::ClassId;
use crate::ty::Ty;

/// The standard library's decorators whose result calls the function with what it was called with.
const HAND_ON: &[&str] = &[
  "abc.abstractmethod",
  "contextlib.asynccontextmanager",
  "contextlib.contextmanager",
  "functools.cache",
  "functools.cached_property",
  "functools.lru_cache",
  "typing.final",
  "typing.override",
];

/// The statements of `body` with those of the `if` statements in it, and `false` if there are others
/// that hold statements: a loop, or a `try`, that may catch what a call in it raises.
fn plain_statements<'s>(body: &'s [Stmt], found: &mut Vec<&'s Stmt>) -> bool {
  body.iter().all(|stmt| {
    found.push(stmt);
    match stmt {
      Stmt::If { body, orelse, .. } => plain_statements(body, found) && plain_statements(orelse, found),
      Stmt::Match { cases, .. } => cases.iter().all(|case| plain_statements(&case.body, found)),
      Stmt::While { .. } | Stmt::For { .. } | Stmt::Try { .. } | Stmt::With { .. } | Stmt::Unsupported { .. } => false,
      _ => true,
    }
  })
}

fn is_name(exprs: &Arena<Expr>, expr: ExprId, name: &str) -> bool {
  matches!(&exprs[expr], Expr::Name(written) if written == name)
}

/// What each `return` of `statements` gives.
fn returned(statements: &[&Stmt]) -> Vec<Option<ExprId>> {
  let values = statements.iter().filter_map(|stmt| match stmt {
    Stmt::Return { value } => Some(*value),
    _ => None,
  });
  values.collect()
}

/// The functions `statements` define as `name`, if they bind it to nothing else.
fn defined_as<'s>(statements: &[&'s Stmt], name: &str) -> Vec<&'s FunctionDef> {
  let assigned = statements.iter().any(|stmt| match stmt {
    Stmt::Assign { target: AssignTarget::Name(bound), .. } => bound == name,
    Stmt::Assign { target: AssignTarget::Attribute { .. }, .. } => false,
    Stmt::Assign { .. } => true,
    _ => false,
  });
  if assigned {
    return Vec::new();
  }
  let functions = statements.iter().filter_map(|stmt| match stmt {
    Stmt::FunctionDef(def) if def.name == name => Some(def),
    _ => None,
  });
  functions.collect()
}

/// Whether `wrapper`, defined in a decorator given `function`, calls it with what it is given first,
/// and sets nothing on that under names not written out, which the function would find.
fn calls_with_its_first(exprs: &Arena<Expr>, wrapper: &FunctionDef, function: &str) -> bool {
  // `@wraps(function)`.
  let only_named = wrapper.decorators.iter().all(|decorator| {
    let Expr::Call { callee, .. } = exprs[*decorator] else {
      return false;
    };
    let Expr::Call { callee: maker, .. } = exprs[callee] else {
      return false;
    };
    matches!(&exprs[maker], Expr::Name(name) | Expr::Attribute { attr: name, .. } if name == "wraps")
  });
  let on_first = &wrapper.on_first;
  let sets_by_name = |name: &String| matches!(name.as_str(), "setattr" | "vars");
  only_named
    // Which the parameter bound to something else is as well.
    && !on_first.dynamic
    && !wrapper.free_names.iter().any(sets_by_name)
    && !wrapper.locals.iter().any(|local| local == function)
    && on_first.first_given_to.iter().any(|called| called == function)
}

/// Whether `decorator` gives back the function it is given, or one that calls it with the object.
fn gives_back_a_method(exprs: &Arena<Expr>, decorator: &FunctionDef) -> bool {
  let Some(function) = decorator.params.first() else {
    return false;
  };
  let mut statements = Vec::new();
  if decorator.is_decorated
    || decorator.is_deferred
    || decorator.is_coroutine
    || decorator.on_first.rebound
    || !plain_statements(&decorator.body, &mut statements)
  {
    return false;
  }
  let returned = returned(&statements);
  let hands_on = |value: &Option<ExprId>| match value.map(|value| &exprs[value]) {
    Some(Expr::Name(name)) if *name == function.name => true,
    Some(Expr::Name(name)) => {
      let wrappers = defined_as(&statements, name);
      !wrappers.is_empty()
        && wrappers.iter().all(|wrapper| calls_with_its_first(exprs, wrapper, &function.name))
    }
    _ => false,
  };
  !returned.is_empty() && returned.iter().all(hands_on)
}

impl TyCheck<'_> {
  /// What `name` holds at the top level of module `module`.
  pub(crate) fn held_by_module(&self, module: usize, name: &str) -> Option<Ty> {
    self.scope.module_variable(module, name).cloned()
  }

  /// Whether applying what the expression `decorator` of module `module` gives, `value` being what
  /// the names in it hold, has the body of a method called with the object first.
  pub(crate) fn hands_object_on(
    &self,
    module: usize,
    decorator: ExprId,
    value: &dyn Fn(ExprId) -> Option<Ty>,
  ) -> bool {
    let exprs = &self.modules[module].exprs;
    // `@made(...)`: what `made` gives is the decorator.
    let (named, arguments) = match &exprs[decorator] {
      Expr::Call { callee, args, .. } => (*callee, Some(args)),
      _ => (decorator, None),
    };
    if let Expr::Attribute { object, attr } = &exprs[named] {
      return match value(*object) {
        Some(Ty::Module(library)) if self.index.module(&library).is_none() => {
          HAND_ON.contains(&format!("{library}.{attr}").as_str())
        }
        _ => false,
      };
    }
    match value(named) {
      Some(Ty::Stub(stub)) => HAND_ON.contains(&&*stub.name),
      Some(Ty::Class { id, .. }) => arguments.is_none() && self.gets_with_object(id),
      Some(Ty::Function { id, .. }) => {
        let info = &self.functions[id];
        if info.altered || info.def.is_decorated {
          return false;
        }
        let exprs = &self.modules[info.module].exprs;
        let Some(arguments) = arguments else {
          return gives_back_a_method(exprs, info.def) || self.makes_a_property(id, false);
        };
        // The function it is to decorate is not given yet.
        arguments.is_empty() && self.makes_a_property(id, true) || {
          let mut statements = Vec::new();
          let returned = match plain_statements(&info.def.body, &mut statements) {
            true => returned(&statements),
            false => Vec::new(),
          };
          !returned.is_empty()
            && returned.iter().all(|value| match value.map(|value| &exprs[value]) {
              Some(Expr::Name(name)) => {
                let made = defined_as(&statements, name);
                !made.is_empty() && made.iter().all(|decorator| gives_back_a_method(exprs, decorator))
              }
              _ => false,
            })
        }
      }
      _ => false,
    }
  }

  /// Whether function `id` gives a property whose getter is its first argument; or, called without
  /// it (`needs_more`), `partial` of itself, that does.
  fn makes_a_property(&self, id: usize, needs_more: bool) -> bool {
    let (def, module) = (self.functions[id].def, self.functions[id].module);
    let exprs = &self.modules[module].exprs;
    let mut statements = Vec::new();
    let Some(getter) = def.params.first().filter(|_| !def.on_first.rebound) else {
      return false;
    };
    if !plain_statements(&def.body, &mut statements) {
      return false;
    }
    let (mut made, mut later) = (false, false);
    for value in returned(&statements) {
      let Some(Expr::Call { callee, args, keywords }) = value.map(|value| &exprs[value]) else {
        return false;
      };
      let Expr::Name(name) = &exprs[*callee] else {
        return false;
      };
      match self.scope.module_variable(module, name) {
        Some(Ty::Stub(stub)) if &*stub.name == "functools.partial" => {
          if !matches!(args.as_slice(), [itself] if is_name(exprs, *itself, &def.name)) {
            return false;
          }
          later = true;
        }
        Some(Ty::Class { id, .. }) if self.gets_with_object(*id) => {
          let given = args.first().copied();
          let given = given.or_else(|| keywords.iter().find(|(name, _)| name == "fget").map(|(_, value)| *value));
          if !given.is_some_and(|given| is_name(exprs, given, &getter.name)) {
            return false;
          }
          made = true;
        }
        _ => return false,
      }
    }
    made && (later || !needs_more)
  }

  /// Whether class `id` of the project is a `property` that, read from an object, calls the function
  /// it was made with, given that object.
  fn gets_with_object(&self, id: ClassId) -> bool {
    let info = &self.classes[id];
    let property = info.mro.iter().any(|base| {
      let listed = self.classes[*base].library_bases.iter().flatten();
      let mut names = listed.map(|base| self.stdlib.get(*base));
      names.any(|base| matches!(&*base, crate::stubs::StubItem::Class { name, .. } if name == "builtins.property"))
    });
    if !property || info.metaclass.is_some() || info.replaced || info.set_by_name {
      return false;
    }
    let held = |name: &str| info.mro.iter().find_map(|base| self.classes[*base].attrs.get(name));
    // Of a method that hands to `attr` what it is given in its place `at`.
    let hands = |method: Option<&Ty>, at: usize, attrs: &[&str]| {
      let Some(method) = method else {
        return true;
      };
      let Ty::Function { id, .. } = method else {
        return false;
      };
      let (def, module) = (self.functions[*id].def, self.functions[*id].module);
      let exprs = &self.modules[module].exprs;
      let mut statements = Vec::new();
      let Some(param) = def.params.get(at) else {
        return false;
      };
      if !plain_statements(&def.body, &mut statements) {
        return false;
      }
      let calls = statements.iter().filter_map(|stmt| match stmt {
        Stmt::Return { value: Some(value) } | Stmt::Expr(value) | Stmt::Assign { value, .. } => match &exprs[*value] {
          Expr::Call { callee, args, keywords } => match &exprs[*callee] {
            Expr::Attribute { attr, .. } if attrs.contains(&attr.as_str()) => Some((args, keywords)),
            _ => None,
          },
          _ => None,
        },
        _ => None,
      });
      let given: Vec<bool> = calls
        .map(|(args, keywords)| {
          let named = keywords.iter().filter(|(name, _)| name == "fget").map(|(_, value)| value);
          args.iter().chain(named).any(|arg| is_name(exprs, *arg, &param.name))
        })
        .collect();
      !given.is_empty() && given.iter().all(|given| *given)
    };
    held("__new__").is_none()
      && hands(held("__init__"), 1, &["__init__"])
      && hands(held("__get__"), 1, &["__get__", "fget"])
  }
}
