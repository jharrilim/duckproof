//! `collections`.

use super::{Known, TyCheck};
use crate::ty::{self, Ty};

pub(super) const KNOWN: &[Known] = &[Known::call("collections.defaultdict", defaultdict)];

/// `collections.defaultdict(factory)`: a dict, with nothing in it, that calls `factory` for a key
/// read that it does not hold and keeps what it gives under the key. Known for a factory that is
/// a builtin class or a function of the project; not for one given anything else, nor with
/// what it starts with.
fn defaultdict(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let factory = match args {
    [] => None,
    [factory] if this.known_factory(factory) => Some(factory.clone()),
    _ => return None,
  };
  let made = this.alloc(Ty::dict_of(ty::Entries::default()));
  if let Ty::Ref(object) = &made {
    let kind = crate::infer::DictKind {
      class: Some("collections.defaultdict"),
      factory,
    };
    this.dict_kinds.insert(object.id, kind);
  }
  Some(made)
}

impl TyCheck<'_> {
  /// Whether calling `factory` with nothing is known here: a builtin class whose call with
  /// nothing gives a value of its own, or a function of the project.
  fn known_factory(&self, factory: &Ty) -> bool {
    match factory {
      Ty::Stub(stub) => BUILTIN_FACTORIES.contains(&&*stub.name),
      Ty::Function { .. } | Ty::BoundMethod { .. } => true,
      _ => false,
    }
  }

  /// What calling `factory`, one [`TyCheck::known_factory`] knows, with nothing gives.
  pub(in crate::infer) fn call_factory(&mut self, factory: &Ty) -> Ty {
    match factory {
      Ty::Stub(stub) => match &*stub.name {
        "builtins.list" => self.alloc(Ty::list_of(Vec::new())),
        "builtins.set" => self.alloc(Ty::Set(Box::new(Ty::Never))),
        "builtins.dict" => self.alloc(Ty::dict_of(ty::Entries::default())),
        "builtins.int" => Ty::Int(Some(0)),
        "builtins.float" => Ty::Float(Some(0.0)),
        "builtins.str" => Ty::Str(Some(String::new())),
        "builtins.bool" => Ty::Bool(Some(false)),
        "builtins.tuple" => Ty::Tuple(Vec::new()),
        _ => Ty::External,
      },
      factory => self.call_with(factory, Vec::new()),
    }
  }
}

/// The builtin classes a `defaultdict` may be given, by what their stubs are named.
const BUILTIN_FACTORIES: &[&str] = &[
  "builtins.list",
  "builtins.set",
  "builtins.dict",
  "builtins.int",
  "builtins.float",
  "builtins.str",
  "builtins.bool",
  "builtins.tuple",
];
