//! `inspect`.

use super::{Known, TyCheck};
use crate::ty::{DescriptorKind, Ty};

pub(super) const KNOWN: &[Known] = &[
  Known::call("inspect.isclass", isclass),
  Known::call("inspect.isfunction", isfunction),
  Known::call("inspect.ismethod", ismethod),
  Known::call("inspect.getmembers", getmembers),
  Known::call("inspect.getmro", getmro),
];

/// The functions of `inspect` that read a callable's parameters (Library Reference,
/// `inspect.signature`, `inspect.getfullargspec`, and Python 2's `inspect.getargspec`): from a
/// function, or the function a bound method holds, they read its code, defaults and
/// annotations, and `__wrapped__` or `__signature__` if set, calling nothing and changing
/// nothing. What they give holds the default values.
const READS_SIGNATURE: &[&str] = &[
  "inspect.signature",
  "inspect.getfullargspec",
  "inspect.getargspec",
];

impl TyCheck<'_> {
  /// Where `stub` reads the signature of `callable` (see [`READS_SIGNATURE`]), a function of
  /// the project whose defaults are all kept, with no annotations and nothing set on it that
  /// the reading follows instead: gives up on its default values only, which what it gives
  /// holds, and says so. `false`, having done nothing, for anything else, which is handed on.
  pub(in crate::infer) fn read_signature(&mut self, stub: &str, callable: &Ty) -> bool {
    if !READS_SIGNATURE.contains(&stub) {
      return false;
    }
    let function = match callable {
      Ty::BoundMethod { function, .. } => &**function,
      other => other,
    };
    let Ty::Function { id, .. } = function else {
      return false;
    };
    let id = *id;
    let def = self.def(id);
    let info = &self.functions[id];
    let plain = def.returns.is_none()
      && def.annotation_callees.is_empty()
      && !info.altered
      && def.params.iter().enumerate().all(|(index, param)| {
        param.annotation.is_none()
          && (param.default.is_none() || info.defaults.get(index).is_some_and(Option::is_some))
      })
      && !info.attrs_lost
      && ["__wrapped__", "__signature__"]
        .iter()
        .all(|name| self.function_dict_has(function, name) == Some(Some(false)));
    if !plain {
      return false;
    }
    let defaults: Vec<Ty> = self.functions[id].defaults.iter().flatten().cloned().collect();
    for default in &defaults {
      self.escape(default);
    }
    true
  }
}

/// `inspect.getmro(cls)`: `cls.__mro__`, which asking changes nothing of, where the order is
/// known (see `TyCheck::class_order`). `None` otherwise: a call not followed.
fn getmro(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [Ty::Class { id, .. }] = args else {
    return None;
  };
  this.class_order(*id).map(Ty::Tuple)
}

/// `inspect.isfunction(value)`: whether the value is a Python function, when what it is says.
fn isfunction(_: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [value] = args else {
    return None;
  };
  Some(Ty::Bool(declared_kind("inspect.isfunction", value)))
}

/// `inspect.ismethod(value)`: whether the value is a bound method of a Python function.
fn ismethod(_: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [value] = args else {
    return None;
  };
  Some(Ty::Bool(declared_kind("inspect.ismethod", value)))
}

/// What the `inspect` predicate `predicate` says of `value`, by what kind of value it is.
/// `None` for a value that does not say, or a predicate not declared here.
fn declared_kind(predicate: &str, value: &Ty) -> Option<bool> {
  match value {
    Ty::Union(members) => {
      let mut each = members.iter().map(|member| declared_kind(predicate, member));
      let first = each.next()??;
      each.all(|known| known == Some(first)).then_some(first)
    }
    Ty::External | Ty::Error | Ty::Declared(_) | Ty::Duck(_) | Ty::Ref(_) | Ty::Callable { .. } => None,
    _ => match predicate {
      "inspect.isfunction" => Some(matches!(value, Ty::Function { .. })),
      "inspect.ismethod" => Some(matches!(value, Ty::BoundMethod { function, .. } if matches!(**function, Ty::Function { .. }))),
      _ => None,
    },
  }
}

/// `inspect.getmembers(cls, predicate)`, `cls` a class of the project whose names are all known
/// (see `TyCheck::class_names`): `(name, getattr(cls, name))` for each name `dir(cls)` gives,
/// sorted by name, keeping those whose value `predicate` says yes to. A predicate of the
/// project's is called with each value, and followed; one of `inspect`'s is answered as
/// declared. The names `object` gives every class are not listed: none of their values is a
/// Python function or a method, so `isfunction` and `ismethod` say no to them, and otherwise
/// each may be in the list, with a value not known. `None` for anything else: a call not
/// followed.
fn getmembers(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let (object, predicate) = match args {
    [object] => (object, None),
    [object, predicate] => (object, Some(predicate)),
    _ => return None,
  };
  let contents = members_of(this, object, predicate)?;
  Some(this.alloc(contents))
}

/// What [`getmembers`] gives, before it is put in the store.
fn members_of(this: &mut TyCheck<'_>, object: &Ty, predicate: Option<&Ty>) -> Option<Ty> {
  // One of several predicates: the list each gives, joined.
  if let Some(Ty::Union(predicates)) = predicate {
    let mut lists = Vec::new();
    for one in predicates {
      if !matches!(one, Ty::Stub(_) | Ty::None) {
        return None;
      }
      lists.push(members_of(this, object, Some(one))?);
    }
    return lists.into_iter().reduce(|joined, list| joined.join(&list));
  }
  let Ty::Class { id, .. } = object else {
    return None;
  };
  let names = this.class_names(*id)?;
  let mut members = Vec::new();
  for name in names {
    // A property read through the class is the property object itself.
    let value = match this.class_attribute(*id, &name) {
      Some(held @ Ty::Descriptor(DescriptorKind::Property(..) | DescriptorKind::Cached, _)) => held.clone(),
      _ => this.lookup_attribute(object, &name)?,
    };
    members.push((name, value));
  }
  let mut kept = Vec::new();
  let mut maybe = Vec::new();
  let pair = |name: &str, value: &Ty| Ty::Tuple(vec![Ty::Str(Some(name.to_string())), value.clone()]);
  let unlisted = Ty::Tuple(vec![Ty::Str(None), Ty::External]);
  match predicate {
    None | Some(Ty::None) => {
      kept.extend(members.iter().map(|(name, value)| pair(name, value)));
      maybe.push(unlisted);
    }
    Some(Ty::Stub(stub)) => {
      let name = stub.name.to_string();
      if !matches!(name.as_str(), "inspect.isfunction" | "inspect.ismethod") {
        return None;
      }
      for (member, value) in &members {
        match declared_kind(&name, value) {
          Some(true) => kept.push(pair(member, value)),
          Some(false) => {}
          None => maybe.push(pair(member, value)),
        }
      }
    }
    Some(Ty::Function { id: function, .. }) => {
      let function = *function;
      for (member, value) in &members {
        let answer = match this.call_value(function, vec![value.clone()]) {
          Some(given) => this.truthiness_of(&given),
          None => {
            this.run_unseen(function);
            this.escape(value);
            None
          }
        };
        match answer {
          Some(true) => kept.push(pair(member, value)),
          Some(false) => {}
          None => maybe.push(pair(member, value)),
        }
      }
      // And with what `object` gives, not listed: any number of times, each value not known.
      let before = this.scope.clone();
      let answer = match this.call_value(function, vec![Ty::External]) {
        Some(given) => this.truthiness_of(&given),
        None => {
          this.run_unseen(function);
          None
        }
      };
      this.scope.merge_as(before, crate::scope::Cause::Ordinary(this.depth()));
      this.scope.leave_conditions(this.depth());
      if answer != Some(false) {
        maybe.push(unlisted);
      }
    }
    Some(_) => return None,
  }
  if maybe.is_empty() {
    return Some(Ty::list_of(kept));
  }
  kept.extend(maybe);
  Some(Ty::List(Box::new(Ty::union(kept)), None))
}

/// `inspect.isclass(value)`: whether the value is a class, when what it is says. It only asks
/// what type the value is, as `isinstance` does, and keeps and changes nothing.
fn isclass(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [value] = args else {
    return None;
  };
  Some(Ty::Bool(this.is_class(value)))
}
