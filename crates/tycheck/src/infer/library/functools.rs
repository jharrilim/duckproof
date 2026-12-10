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
  Known::call("functools.update_wrapper", update_wrapper),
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
  let mut functions = Vec::new();
  wrapper.functions(&mut functions);
  for id in functions {
    this.functions[id].renamed = true;
  }
  // What was set on `wrapped` is set on `wrapper` too (its `__dict__` updated with
  // `wrapped`'s), and `wrapped` is kept as `wrapper.__wrapped__`.
  if let [wrapped] = made_with
    && let Some(dict) = TyCheck::function_dict(&wrapper)
  {
    let dict = Ty::Ref(dict);
    match TyCheck::function_dict(wrapped) {
      Some(from) => this.update_dict_with(&dict, &Ty::Ref(from)),
      None if matches!(wrapped, Ty::Function { .. }) => this.forget_held(&dict),
      None => {}
    }
    this.assign_item_into(&dict, Ty::Str(Some("__wrapped__".to_string())), wrapped.clone());
  }
  wrapper
}

/// `functools.update_wrapper(wrapper, wrapped)`, both functions of the project's: what
/// `functools.wraps(wrapped)(wrapper)` does, which is this call made later. Anything else is
/// checked against the stub.
fn update_wrapper(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  match args {
    [wrapper @ Ty::Function { .. }, wrapped @ Ty::Function { .. }] => {
      Some(wraps(this, std::slice::from_ref(wrapped), wrapper.clone()))
    }
    _ => None,
  }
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
