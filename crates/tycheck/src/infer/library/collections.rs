//! `collections`.

use crate::ty::SetKind;
use super::{Known, TyCheck};
use crate::ty::{self, Ty};

pub(super) const KNOWN: &[Known] = &[Known::call("collections.defaultdict", defaultdict)];

/// `collections.defaultdict(factory)`: a dict, with nothing in it, that calls `factory` with
/// nothing for a key read that it does not hold, and keeps what it gives under the key (Library
/// Reference, `collections.defaultdict`). The factory may be any callable; `None`, or none, is
/// none. Not known with what it starts with.
fn defaultdict(this: &mut TyCheck<'_>, args: &[Ty]) -> Option<Ty> {
  let factory = match args {
    [] | [Ty::None] => None,
    [factory] => Some(factory.clone()),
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
  /// What calling `factory` with nothing gives: a builtin class's empty value, an empty dict of
  /// a class of `collections` built on `dict`, or what calling anything else gives (a function
  /// of the project is followed; what is not, is not known).
  pub(in crate::infer) fn call_factory(&mut self, factory: &Ty) -> Ty {
    match factory {
      Ty::Stub(stub) => match &*stub.name {
        "builtins.list" => self.alloc(Ty::list_of(Vec::new())),
        "builtins.set" => self.alloc(Ty::set_of(SetKind::Set, crate::ty::Entries::default())),
        "builtins.dict" => self.alloc(Ty::dict_of(ty::Entries::default())),
        "builtins.int" => Ty::Int(Some(0)),
        "builtins.float" => Ty::Float(Some(0.0)),
        "builtins.str" => Ty::Str(Some(String::new().into())),
        "builtins.bool" => Ty::Bool(Some(false)),
        "builtins.tuple" => Ty::Tuple(Vec::new()),
        "builtins.frozenset" => self.alloc(Ty::set_of(SetKind::Frozen, crate::ty::Entries::default())),
        class @ ("collections.OrderedDict" | "collections.defaultdict") => {
          let made = self.alloc(Ty::dict_of(ty::Entries::default()));
          if let Ty::Ref(object) = &made {
            let class = match class {
              "collections.OrderedDict" => "collections.OrderedDict",
              _ => "collections.defaultdict",
            };
            let kind = crate::infer::DictKind {
              class: Some(class),
              factory: None,
            };
            self.dict_kinds.insert(object.id, kind);
          }
          made
        }
        _ => Ty::External,
      },
      factory => self.call_with(factory, Vec::new()),
    }
  }
}
