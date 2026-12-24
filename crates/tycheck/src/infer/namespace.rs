//! A module's namespace as a dict: what `globals()` gives, and `vars()` or `locals()` at module
//! level, or `vars(module)` for a module of the project. It is the module's names, now and
//! whenever it is used later: what is put in it under a name written out binds that name, what
//! is read under one is what the name holds, and what is deleted unbinds it.
//!
//! What is not followed through it is done to the names as a whole. Put in under a name not
//! known, any name may be rebound. Read under one, or gone through, what the module holds is
//! handed on, as to code that is not followed. Handed to such code itself (`exec(code, g)`),
//! everything the module holds is handed on and any name may be rebound
//! ([`TyCheck::hand_namespace`]).

use super::TyCheck;
use crate::ty::{Key, Ty};

impl TyCheck<'_> {
  /// The namespace of `module`, the project's, as a value; `None` where its name does not
  /// resolve to it (two files of one name).
  pub(super) fn namespace_of(&self, module: usize) -> Option<Ty> {
    let name = self.index.name(module);
    (self.index.module(name) == Some(module)).then(|| Ty::Namespace(name.into()))
  }

  /// `namespace[key]`.
  pub(super) fn namespace_item(&mut self, name: &str, key: &Ty) -> Ty {
    let Some(module) = self.index.module(name) else {
      return Ty::External;
    };
    if let Ty::Str(Some(key)) = key {
      // A name it certainly does not bind raises `KeyError`, which is not reported.
      return self.namespace_name(module, key).unwrap_or(Ty::External);
    }
    self.modules_handed_on(vec![module]);
    Ty::External
  }

  /// What name `key` of `module` holds, or `None` if the module certainly does not bind it.
  /// One it has without a statement binding it (`__spec__`, or what something not followed
  /// may have set) is not known.
  fn namespace_name(&self, module: usize, key: &str) -> Option<Ty> {
    if let Some(held) = self.scope.module_variable(module, key) {
      return Some(held.clone());
    }
    let name = self.index.name(module);
    (!self.module_lacks(name, key)).then_some(Ty::External)
  }

  /// `namespace[key] = value`.
  pub(super) fn namespace_put(&mut self, name: &str, key: &Ty, value: Ty) {
    let Some(module) = self.index.module(name) else {
      self.forget_held(&value);
      return;
    };
    match key {
      Ty::Str(Some(key)) => self.bind_in_namespace(module, key, value),
      _ => self.namespace_rebound(module, &value),
    }
  }

  /// Binds name `key` of `module` to `value`, through its namespace.
  fn bind_in_namespace(&mut self, module: usize, key: &str, value: Ty) {
    // A function of the module given something else from another: calls through the name no
    // longer reach it, as for `module.name = value`.
    if module != self.current {
      let name = self.index.name(module).to_string();
      self.note_replaced(&name, key);
    }
    self.scope.set_module_variable(module, key, value);
  }

  /// `del namespace[key]`.
  pub(super) fn namespace_delete(&mut self, name: &str, key: &Ty) {
    let Some(module) = self.index.module(name) else {
      return;
    };
    // Unbound: read again, it raises `NameError`, which is not reported. Under a name not
    // known, any name may be unbound: what each holds, if it is still bound, is the same.
    if let Ty::Str(Some(key)) = key
      && self.scope.module_variable(module, key).is_some()
    {
      self.scope.set_module_variable(module, key, Ty::External);
    }
  }

  /// Any name of `module` may have been bound to `value`: each holds what it held, or that.
  /// One it does not bind may now be bound to it, which a read of it does not rely on (see
  /// [`TyCheck::namespace_name`]).
  pub(super) fn namespace_rebound(&mut self, module: usize, value: &Ty) {
    for (name, held) in self.scope.module_variables(module) {
      self.scope.set_module_variable(module, &name, held.join(value));
    }
    // And it may bind names it did not: what it has is no longer known.
    if !self.scope.is_forgetting() {
      self.given_unseen.modules.insert(module);
    }
  }

  /// `namespace.method(args, **keywords)`, its arguments evaluated: what it gives.
  pub(super) fn namespace_method(
    &mut self,
    name: &str,
    method: &str,
    args: &[Ty],
    keywords: &[(String, Ty)],
  ) -> Ty {
    let Some(module) = self.index.module(name) else {
      for value in args.iter().chain(keywords.iter().map(|(_, value)| value)) {
        self.escape(value);
      }
      return Ty::External;
    };
    let named = |key: &Ty| match key {
      Ty::Str(Some(key)) => Some(key.clone()),
      _ => None,
    };
    match (method, args, keywords.is_empty()) {
      ("get", [key] | [key, _], true) => {
        let default = args.get(1).cloned().unwrap_or(Ty::None);
        match named(key) {
          Some(key) => self.namespace_name(module, &key).unwrap_or(default),
          None => {
            self.modules_handed_on(vec![module]);
            Ty::External
          }
        }
      }
      ("setdefault", [key] | [key, _], true) => {
        let default = args.get(1).cloned().unwrap_or(Ty::None);
        match named(key) {
          Some(key) => match self.namespace_name(module, &key) {
            Some(Ty::External) if self.scope.module_variable(module, &key).is_none() => {
              // It may be there, or be put there now.
              self.bind_in_namespace(module, &key, Ty::External);
              self.forget_held(&default);
              Ty::External
            }
            Some(held) => held,
            None => {
              self.bind_in_namespace(module, &key, default.clone());
              default
            }
          },
          None => {
            self.modules_handed_on(vec![module]);
            self.namespace_rebound(module, &default);
            Ty::External
          }
        }
      }
      ("pop", [key] | [key, _], true) => match named(key) {
        Some(key) => {
          let default = args.get(1).cloned().unwrap_or(Ty::Never);
          let held = self.namespace_name(module, &key);
          if self.scope.module_variable(module, &key).is_some() {
            self.scope.set_module_variable(module, &key, Ty::External);
          }
          match held {
            Some(Ty::External) => Ty::External,
            Some(held) => held,
            None => default,
          }
        }
        None => {
          self.modules_handed_on(vec![module]);
          Ty::External
        }
      },
      // What a dict given holds, each under a name written out, then each keyword.
      ("update", [] | [_], _) => {
        let mut followed = true;
        if let [other] = args {
          match self.load(other) {
            Ty::Dict {
              entries: Some(entries),
              ..
            } => {
              for (key, entry) in entries.iter() {
                let Key::Str(key) = key else {
                  followed = false;
                  continue;
                };
                let value = match (entry.present, self.scope.module_variable(module, key)) {
                  (true, _) => entry.value.clone(),
                  (false, Some(held)) => held.join(&entry.value),
                  (false, None) => Ty::External,
                };
                self.bind_in_namespace(module, key, value);
              }
            }
            _ => followed = false,
          }
        }
        for (key, value) in keywords {
          self.bind_in_namespace(module, key, value.clone());
        }
        if !followed {
          // Any name may now hold anything the dict given held.
          for value in args {
            self.forget_held(value);
          }
          self.namespace_rebound(module, &Ty::External);
        }
        Ty::None
      }
      // Names: strings.
      ("keys" | "__len__" | "__contains__" | "__iter__", _, true) => Ty::External,
      // What it holds, to be gone through.
      ("values" | "items" | "copy", [], true) => {
        self.modules_handed_on(vec![module]);
        Ty::External
      }
      // Anything else may do anything to it.
      _ => {
        for value in args.iter().chain(keywords.iter().map(|(_, value)| value)) {
          self.escape(value);
        }
        self.namespace_handed_on(module);
        Ty::External
      }
    }
  }

  /// What the module named `name` holds is gone through (`{**globals()}`): handed on.
  pub(super) fn namespace_gone_through(&mut self, name: &str) {
    if let Some(module) = self.index.module(name) {
      self.modules_handed_on(vec![module]);
    }
  }

  /// `namespace.attr`, not called here: a method kept to be called later, when what it does is
  /// not followed. One that only reads hands on what the module holds; any other, the
  /// namespace itself.
  pub(super) fn namespace_attribute(&mut self, name: &str, attr: &str) -> Ty {
    let Some(module) = self.index.module(name) else {
      return Ty::External;
    };
    match attr {
      "get" | "keys" | "values" | "items" | "copy" | "__contains__" | "__getitem__" | "__len__"
      | "__iter__" => self.modules_handed_on(vec![module]),
      _ => self.namespace_handed_on(module),
    }
    Ty::External
  }

  /// Every namespace `ty` holds, or what it reaches does, is handed to code that is not
  /// followed.
  pub(super) fn namespaces_handed_on(&mut self, ty: &Ty) {
    self.namespaces_handed_on_all(std::slice::from_ref(ty));
  }

  /// [`TyCheck::namespaces_handed_on`] of each of `values`.
  pub(super) fn namespaces_handed_on_all(&mut self, values: &[Ty]) {
    for name in self.scope.heap.namespaces_all(values) {
      if let Some(module) = self.index.module(&name) {
        self.namespace_handed_on(module);
      }
    }
  }

  /// The namespace of `module` is handed to code that is not followed (see
  /// [`TyCheck::hand_namespace`]). Not again while it is: its own names may hold it.
  fn namespace_handed_on(&mut self, module: usize) {
    if self.usage.handing_namespaces.contains(&module) {
      return;
    }
    self.usage.handing_namespaces.push(module);
    crate::heap::giving_up_for("held by a module whose namespace was handed on", || {
      self.hand_namespace(module)
    });
    self.usage.handing_namespaces.pop();
  }
}
