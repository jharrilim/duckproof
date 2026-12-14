//! `functools`.

use super::{Known, Maker, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[
  Known::maker(
    "functools.wraps",
    Maker {
      takes: &[1],
      keywords: false,
      applied: |this, made_with, applied| match applied {
        [one] => Some(wraps(this, made_with, one.clone())),
        _ => None,
      },
    },
  ),
  Known::call_with_gaps("functools.update_wrapper", update_wrapper),
  Known::call("functools.reduce", reduce),
  // `lru_cache(function)` (Python 3.8) or `lru_cache(maxsize, typed)(function)`.
  Known {
    name: "functools.lru_cache",
    call: Some(cache_directly),
    maker: Some(Maker {
      takes: &[0, 1, 2],
      keywords: true,
      applied: |this, made_with, applied| match applied {
        [one] => Some(cached(this, made_with, one.clone())),
        _ => None,
      },
    }),
    base: None,
    gaps: false,
  },
  Known::call("functools.cache", cache_directly),
  Known::call("functools.cached_property", cached_property),
  Known::call("functools.partial", partial),
];

/// `functools.lru_cache(function)` or `functools.cache(function)`, a function of the project's
/// given: see [`cached`]. `None` otherwise (`lru_cache(128)` makes a decorator).
fn cache_directly(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  match args {
    [function @ Ty::Function { .. }] => Some(cached(this, &[], function.clone())),
    _ => None,
  }
}

/// The wrapper `functools.lru_cache` and `functools.cache` make of a function: the function,
/// called when the wrapper is (marked so that a call may be answered from the cache); with
/// `cache_clear` and the like (see `TyCheck::functions`). Nothing runs when it is made.
fn cached(this: &mut TyCheck<'_>, _: &[Ty], function: Ty) -> Ty {
  match &function {
    Ty::Function { id, .. } => {
      this.functions[*id].cached = true;
      function
    }
    _ => {
      this.escape(&function);
      Ty::External
    }
  }
}

/// `functools.cached_property(function)`: what a class holds under the name (see
/// `DescriptorKind::Cached`).
fn cached_property(_: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  match args {
    [function @ Ty::Function { .. }] => Some(Ty::Descriptor(
      crate::ty::DescriptorKind::Cached,
      Box::new(function.clone()),
    )),
    _ => None,
  }
}

/// `functools.partial(function, argument)`: the function, with the argument given first, as a
/// method is with its object. More arguments, or keywords, are not followed here.
fn partial(_: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  match args {
    [function @ Ty::Function { .. }, first] => Some(Ty::BoundMethod {
      receiver: Box::new(first.clone()),
      function: Box::new(function.clone()),
    }),
    _ => None,
  }
}

/// `functools.wraps(wrapped)(wrapper)`: `wrapper` itself, given `wrapped`'s name, docstring and
/// the like, so that its own `__name__` is no longer what its definition says, and what is set
/// on `wrapped`, with `wrapped` itself as `__wrapped__`.
fn wraps(this: &mut TyCheck<'_>, made_with: &[Ty], wrapper: Ty) -> Ty {
  match made_with {
    [wrapped] => wrap_with(this, wrapped, wrapper, true, true),
    _ => wrap_with_nothing(this, wrapper),
  }
}

/// [`wraps`] given no `wrapped`: only renamed.
fn wrap_with_nothing(this: &mut TyCheck<'_>, wrapper: Ty) -> Ty {
  let mut functions = Vec::new();
  wrapper.functions(&mut functions);
  for id in functions {
    this.functions[id].renamed = true;
  }
  wrapper
}

/// What `update_wrapper` does (Library Reference, `functools.update_wrapper`): `wrapper` given
/// `wrapped`'s name and the like where `renamed` (`__name__` among the names assigned), its
/// `__dict__` updated with `wrapped`'s where `dict_updated`, and `wrapped` kept as its
/// `__wrapped__`. A class's `__dict__` puts what the class has into the function's, which is
/// then not known.
fn wrap_with(this: &mut TyCheck<'_>, wrapped: &Ty, wrapper: Ty, renamed: bool, dict_updated: bool) -> Ty {
  if renamed {
    let mut functions = Vec::new();
    wrapper.functions(&mut functions);
    for id in functions {
      this.functions[id].renamed = true;
    }
  }
  if let Some(dict) = TyCheck::function_dict(&wrapper) {
    let dict = Ty::Ref(dict);
    if dict_updated {
      match TyCheck::function_dict(wrapped) {
        Some(from) => this.update_dict_with(&dict, &Ty::Ref(from)),
        None if matches!(wrapped, Ty::Function { .. } | Ty::Class { .. }) => this.forget_held(&dict),
        None => {}
      }
    }
    this.assign_item_into(&dict, Ty::Str(Some("__wrapped__".to_string())), wrapped.clone());
  }
  wrapper
}

/// The names `update_wrapper` assigns and updates when not told (`WRAPPER_ASSIGNMENTS`, with
/// what each version adds, and `WRAPPER_UPDATES`).
const ASSIGNED: &[&str] = &[
  "__module__",
  "__name__",
  "__qualname__",
  "__doc__",
  "__annotations__",
  "__type_params__",
];

/// `functools.update_wrapper(wrapper, wrapped, assigned, updated)`, `wrapper` a function of
/// the project's and `wrapped` one too, or a class of the project's with no metaclass, which
/// answers the names read from it as it is: what `functools.wraps(wrapped)(wrapper)` does, which
/// is this call made later, with the names `assigned` and `updated` say, when they are among
/// those it takes when not told. Nothing of `wrapped` is called. Anything else is checked
/// against the stub.
fn update_wrapper(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let (wrapper, wrapped, rest) = match args {
    [wrapper @ Ty::Function { .. }, wrapped, rest @ ..] if rest.len() <= 2 => (wrapper, wrapped, rest),
    _ => return None,
  };
  match wrapped {
    Ty::Function { .. } => {}
    Ty::Class { id, .. } if this.classes[*id].metaclass.is_none() => {}
    _ => return None,
  }
  let names = |given: Option<&Ty>, default: &[&str]| -> Option<Vec<String>> {
    match given {
      None | Some(Ty::Absent) => Some(default.iter().map(|name| name.to_string()).collect()),
      Some(Ty::Tuple(items)) => items
        .iter()
        .map(|item| match item {
          Ty::Str(Some(name)) => Some(name.clone()),
          _ => None,
        })
        .collect(),
      _ => None,
    }
  };
  let assigned = names(rest.first(), ASSIGNED)?;
  let updated = names(rest.get(1), &["__dict__"])?;
  if !assigned.iter().all(|name| ASSIGNED.contains(&name.as_str()))
    || !updated.iter().all(|name| name == "__dict__")
  {
    return None;
  }
  let renamed = assigned.iter().any(|name| name == "__name__");
  Some(wrap_with(this, wrapped, wrapper.clone(), renamed, !updated.is_empty()))
}

/// `functools.reduce(function, iterable[, initial])`: `function` called with what it gave so far
/// (at first `initial`, or else the first item) and each item in turn, giving what it gave last;
/// so with no `initial` and one item, that item, and `function` is not called. Only for items
/// known one by one (a tuple, or a list of known items); otherwise it is said nothing of.
fn reduce(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let (function, iterable, initial) = match args {
    [function, iterable] => (function, iterable, None),
    [function, iterable, initial] => (function, iterable, Some(initial)),
    _ => return None,
  };
  let items = match this.load(iterable) {
    Ty::Tuple(items) => items,
    Ty::List(_, Some(items)) => items.into_inner(),
    _ => return None,
  };
  let mut items = items.into_iter();
  // No items and no `initial` raises `TypeError`, which the stub says nothing of.
  let mut done = match initial {
    Some(initial) => initial.clone(),
    None => items.next()?,
  };
  for item in items {
    done = this.call_with(function, vec![done, item]);
  }
  Some(done)
}
