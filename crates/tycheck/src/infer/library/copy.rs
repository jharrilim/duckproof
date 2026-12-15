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
  this.copy_of(value, false, &mut Vec::new(), &mut None)
}

/// `copy.deepcopy(value)`, when what the copy is can be worked out.
fn deepcopy(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let [value] = args else {
    return None;
  };
  let since = crate::heap::next_write();
  let mut memo = None;
  let copy = this.copy_of(value, true, &mut Vec::new(), &mut memo);
  // `deepcopy` writes into the memo after each `__deepcopy__` call (the copy under the
  // object's `id`, and the object in a list under the memo's), which matters only where the
  // memo is kept: a hook that stored it, somewhere it was put since, or in what it gave.
  if let Some(Ty::Ref(made)) = &memo {
    let kept = this.scope.heap.refers_since(since, made.id)
      || this.modules_refer_to(made.id)
      || copy
        .as_ref()
        .is_some_and(|copy| this.scope.heap.reachable(copy).iter().any(|object| object.id == made.id));
    if kept {
      this.escape(&Ty::Ref(*made));
    }
  }
  copy
}

impl TyCheck<'_> {
  /// A copy of `value`, as `copy.copy` makes it, or `copy.deepcopy` with `deep`: a new list,
  /// set, dict or object of a class of the project holding what the original does, or, deep,
  /// copies of it. A class, function or value that does not change is itself. `None` where
  /// what is copied is not known, or says how it is copied other than by `__copy__` (`copy`)
  /// or `__deepcopy__` (`deepcopy`), which are called as `copy` calls them: `cls.__copy__(x)`,
  /// and `x.__deepcopy__(memo)` with the memo of the whole copy, a dict that starts empty.
  /// `copied`: the objects copied so far, with their copies; `memo`, that dict, once made.
  pub(super) fn copy_of(
    &mut self,
    value: &Ty,
    deep: bool,
    copied: &mut Vec<(ObjectRef, Ty)>,
    memo: &mut Option<Ty>,
  ) -> Option<Ty> {
    // How else a class may say how its objects are copied, which is not followed: the
    // reduction `copy` falls back on, and what that asks of the object.
    const HOOKS: &[&str] = &[
      "__reduce__",
      "__reduce_ex__",
      "__getstate__",
      "__setstate__",
      "__getnewargs__",
      "__getnewargs_ex__",
      "__new__",
      "__getattr__",
    ];
    let copy_held = |this: &mut Self, copied: &mut Vec<(ObjectRef, Ty)>, memo: &mut Option<Ty>, held: &Ty| match deep {
      true => this.copy_of(held, deep, copied, memo),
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
          copies.push(copy_held(self, copied, memo, item)?);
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
        if let Ty::Instance { class, attrs, .. } = &contents {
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
          // The hook of the copy asked for, which `copy` asks first: `copy` reads `__copy__`
          // from the class, `deepcopy` reads `__deepcopy__` from the object, which may hold one
          // of its own.
          let hook = if deep { "__deepcopy__" } else { "__copy__" };
          if defines(&hook) {
            let class = *class;
            if deep && attrs.contains_key(hook) {
              return None;
            }
            if self.class_attribute(class, hook).is_none() {
              return None;
            }
            let made = if deep {
              let memo = match memo {
                Some(memo) => memo.clone(),
                None => {
                  let made = self.alloc(Ty::dict_of(crate::ty::Entries::default()));
                  *memo = Some(made.clone());
                  made
                }
              };
              let made = self.call_dunder(value, hook, vec![memo.clone()])?;
              // Then, unless it gave the object itself, `deepcopy` keeps the copy for it; what it
              // writes into the memo is seen to in `deepcopy`.
              if self.identical(&made, value) != Some(true) {
                copied.push((*target, made.clone()));
              }
              made
            } else {
              self.call_dunder(value, hook, Vec::new())?
            };
            return Some(made);
          }
          // Without it, the other ways a class says how it is copied, which `copy` asks only
          // then.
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
              copies.insert(attr.clone(), copy_held(self, copied, memo, held)?);
            }
            Ty::Instance {
              class,
              name,
              attrs: copies.into(),
              partial,
            }
          }
          Ty::List(element, _) => Ty::List(Box::new(copy_held(self, copied, memo, &element)?), None),
          Ty::Set(element) => Ty::Set(Box::new(copy_held(self, copied, memo, &element)?)),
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
                    value: copy_held(self, copied, memo, &entry.value)?,
                    present: entry.present,
                  };
                  copies.insert(name, entry);
                }
                Some(copies.into())
              }
              None => None,
            };
            Ty::Dict {
              key: Box::new(copy_held(self, copied, memo, &key)?),
              value: Box::new(copy_held(self, copied, memo, &value)?),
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
          copies.push(copy_held(self, copied, memo, member)?);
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

impl TyCheck<'_> {
  /// Whether a module-level variable of a module that has run refers to object `id` directly.
  fn modules_refer_to(&self, id: crate::ty::ObjId) -> bool {
    let mut found = Vec::new();
    (0..self.modules.len()).any(|module| {
      self.scope.module_vars(module).any(|(_, value)| {
        found.clear();
        value.objects(&mut found);
        found.iter().any(|object| object.id == id)
      })
    })
  }
}
