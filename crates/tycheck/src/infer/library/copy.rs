//! `copy`.

use super::{Known, TyCheck};
use crate::ty::{self, ObjectRef, Ty};

pub(super) const KNOWN: &[Known] = &[
  Known::call("copy.copy", copy),
  Known::call("copy.deepcopy", deepcopy),
];

/// `copy.copy(value)`, when what the copy is can be worked out.
fn copy(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [value] = args else {
    return None;
  };
  this.copy_of(value, false, &mut Vec::new())
}

/// `copy.deepcopy(value)`, when what the copy is can be worked out.
fn deepcopy(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [value] = args else {
    return None;
  };
  this.copy_of(value, true, &mut Vec::new())
}

impl TyCheck<'_> {
  /// A copy of `value`, as `copy.copy` makes it, or `copy.deepcopy` with `deep`: a new list,
  /// set, dict or object of a class of the project holding what the original does, or, deep,
  /// copies of it. A class, function or value that does not change is itself. `None` where
  /// the copy runs code of the project's (a class that says how it is copied) or what is
  /// copied is not known. `copied`: the objects copied so far, with their copies.
  pub(super) fn copy_of(
    &mut self,
    value: &Ty,
    deep: bool,
    copied: &mut Vec<(ObjectRef, Ty)>,
  ) -> Option<Ty> {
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
      | Ty::Str(_) | Ty::StrAround(_)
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
        // A `defaultdict`'s copy has its factory too, or, deep, a copy of it: the same function
        // or class, and a factory of another kind is not followed.
        let kind = self.dict_kinds.get(&target.id).cloned();
        let plain = |factory: &Ty| {
          matches!(factory, Ty::Function { .. } | Ty::Class { .. } | Ty::Stub(_))
        };
        if deep
          && kind
            .as_ref()
            .and_then(|kind| kind.factory.as_ref())
            .is_some_and(|factory| !plain(factory))
        {
          return None;
        }
        // Made first, so that what holds itself holds its copy.
        let copy = self.alloc(contents.emptied());
        copied.push((*target, copy.clone()));
        if let (Some(kind), Ty::Ref(made)) = (kind, &copy) {
          self.dict_kinds.insert(made.id, kind);
        }
        let contents = match contents {
          Ty::Instance {
            class,
            name,
            attrs,
            partial,
          } => {
            let mut copies = crate::hash::IndexMap::default();
            for (attr, held) in attrs.iter() {
              copies.insert(attr.clone(), copy_held(self, copied, held)?);
            }
            Ty::Instance {
              class,
              name,
              attrs: copies.into(),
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
                let mut copies = ty::Entries::default();
                for (name, entry) in entries.into_inner() {
                  let entry = ty::Entry {
                    value: copy_held(self, copied, &entry.value)?,
                    present: entry.present,
                  };
                  copies.insert(name, entry);
                }
                Some(copies.into())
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
}
