//! `threading` (and `_thread`, where its `local` is defined).
//!
//! Thread-local data (Library Reference, `threading`): an object of `threading.local` holds the
//! attributes set on it, each thread its own. On the thread that sets them it is an object like
//! any other, with nothing of its own but what `object` has. So the class is held as a class of
//! the project with nothing in it, which `local()` makes objects of and a class built on it
//! inherits from; as a value it is still the library's class (`type(store) is threading.local`).

use super::{Base, Known, TyCheck};
use crate::ty::Ty;

pub(super) const KNOWN: &[Known] = &[
  Known::base("_thread._local", Base::ThreadLocal),
  Known::base("_threading_local.local", Base::ThreadLocal),
];

impl TyCheck<'_> {
  /// The class of the project that library class `stub` is held as, made the first time it is
  /// asked for: one with nothing of its own, built on `object` alone.
  pub(in crate::infer) fn library_class(&mut self, stub: &crate::ty::StubRef) -> usize {
    if let Some(&id) = self.defined.library_classes.get(&stub.id) {
      return id;
    }
    let id = self.classes.len();
    let (module, name) = match stub.name.rsplit_once('.') {
      Some((module, name)) => (module.to_string(), name.to_string()),
      None => (String::new(), stub.name.to_string()),
    };
    self.classes.push(crate::infer::ClassInfo {
      dunder_module: Ty::Str(Some(module.into())),
      plainly_outside: false,
      module: self.current,
      name,
      attrs: Default::default(),
      mro: vec![id],
      bases: None,
      opaque: false,
      holds_dict: false,
      wraps_function: None,
      library_bases: None,
      why: None,
      attr_why: Default::default(),
      reads_hooked: false,
      getattr_hooked: false,
      writes_hooked: false,
      construction_unknown: false,
      made_by_metaclass: false,
      metaclass: None,
      made_by: None,
      strings: Vec::new(),
      plain_values: Vec::new(),
      volatile: Vec::new(),
      written_in_bodies: Vec::new(),
      metatype: false,
      set_by_name: false,
      checks_instances: false,
      patches: 0,
      outside: false,
      trusted: vec![id],
      replaced: false,
      handed_on: false,
      made_once: true,
      declared: Default::default(),
      declared_in_body: Default::default(),
      says_get: false,
      decorated: false,
      dataclass: false,
      docstring: false,
      changed_in_project: false,
      slots: Vec::new(),
      slots_unknown: false,
      test_case: None,
      skipped: false,
      unknown_base: false,
      impure_writes: Vec::new(),
      attrs_given_up: 0,
    });
    self.defined.library_classes.insert(stub.id, id);
    self.defined.library_class_of.insert(id, Ty::Stub(stub.clone()));
    id
  }

  /// Class `class` as a value: the class itself, or the library's class it stands for.
  pub(in crate::infer) fn class_as_value(&self, class: usize) -> Ty {
    match self.defined.library_class_of.get(&class) {
      Some(library) => library.clone(),
      None => Ty::Class {
        id: class,
        name: self.classes[class].name.clone().into(),
      },
    }
  }

  /// The library class one of the classes `class` inherits from stands for, with the stub of
  /// each: `isinstance` asks it of library classes.
  pub(in crate::infer) fn library_classes_inherited(&self, class: usize) -> Vec<u32> {
    self.classes[class]
      .mro
      .iter()
      .filter_map(|base| match self.defined.library_class_of.get(base) {
        Some(Ty::Stub(stub)) => Some(stub.id),
        _ => None,
      })
      .collect()
  }
}
