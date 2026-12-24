//! `isinstance()` and `issubclass()`: whether an object is of a class.

use crate::ty::SetKind;
use super::*;

/// Builtin classes an object of a class of the project is never an instance of, unless the
/// class inherits from something outside the project.
/// The method resolution order of builtin class `name` (`builtins.str`), as Python 3 has it:
/// the class and `object`, with `int` between them for `bool`. `None` for anything else.
pub(super) fn builtin_mro(name: &str) -> Option<&'static [&'static str]> {
  let name = name.strip_prefix("builtins.")?;
  Some(match name {
    "object" => &["object"],
    "bool" => &["bool", "int", "object"],
    "str" => &["str", "object"],
    "bytes" => &["bytes", "object"],
    "int" => &["int", "object"],
    "float" => &["float", "object"],
    "complex" => &["complex", "object"],
    "list" => &["list", "object"],
    "tuple" => &["tuple", "object"],
    "dict" => &["dict", "object"],
    "set" => &["set", "object"],
    "frozenset" => &["frozenset", "object"],
    "bytearray" => &["bytearray", "object"],
    _ => return None,
  })
}

/// Whether an object is of one of several classes (`isinstance(object, (A, B))`), by whether it is of
/// each.
fn of_any(each: &[Option<bool>]) -> Option<bool> {
  if each.contains(&Some(true)) {
    Some(true)
  } else if each.iter().all(|known| *known == Some(false)) {
    Some(false)
  } else {
    None
  }
}

/// Whether an abstract class of the library takes for its own only what inherits from it or is registered with
/// it: those of `numbers`, and of `collections.abc` the ones with no `__subclasshook__`. The builtin types
/// registered with the latter are said by the stubs to inherit from them.
fn registers_only(source: &str, name: &str) -> bool {
  match source {
    "numbers" => true,
    "typing" | "collections.abc" | "_collections_abc" => matches!(
      name.rsplit('.').next().unwrap_or(name),
      "Sequence" | "MutableSequence" | "AbstractSet" | "MutableSet" | "Mapping" | "MutableMapping"
    ),
    _ => false,
  }
}

/// Whether the builtin type `builtin` is registered with `class` of `numbers`, or with one that inherits from
/// it: `int` is an `Integral`, `float` a `Real` and `complex` a `Complex`.
fn is_number(builtin: &str, class: &str) -> bool {
  let above: &[&str] = match builtin {
    "int" | "bool" | "long" => &["Integral", "Rational", "Real", "Complex", "Number"],
    "float" => &["Real", "Complex", "Number"],
    "complex" => &["Complex", "Number"],
    _ => &[],
  };
  above.contains(&class.rsplit('.').next().unwrap_or(class))
}

impl<'m> TyCheck<'m> {
  /// Whether a value of type `ty` is a class, when that is certain either way: an object of a
  /// class built only from the project's is not, unless that class is a metaclass.
  pub(in crate::infer) fn is_class(&self, ty: &Ty) -> Option<bool> {
    // What a declared object is is taken on trust, not known.
    if self.scope.heap.is_declared(ty) {
      return None;
    }
    match &self.load(ty) {
      Ty::Class { .. } => Some(true),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Bool(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::None
      | Ty::List(..)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Function { .. }
      | Ty::BoundMethod { .. }
      | Ty::Module(_) => Some(false),
      Ty::Instance { class, .. } => {
        let only_the_projects = !self.is_opaque(*class)
          && !self.classes[*class]
            .mro
            .iter()
            .any(|base| self.classes[*base].outside);
        only_the_projects.then_some(false)
      }
      Ty::Union(members) => same_for_each(members.iter().map(|member| self.is_class(member))),
      _ => None,
    }
  }

  /// Whether `isinstance` asks class `id` nothing but what a class of the standard library does: every
  /// class it inherits from is known, and none of the project's has a hook for it.
  pub(super) fn checks_as_abstract_only(&self, id: usize) -> bool {
    let plain = |base: &usize| {
      let info = &self.classes[*base];
      let hooked = ["__subclasshook__", "__metaclass__"].iter().any(|name| info.attrs.contains_key(*name));
      info.library_bases.is_some() && !info.replaced && !info.set_by_name && !hooked
    };
    self.classes[id].metaclass.is_none() && self.classes[id].mro.iter().all(plain)
  }

  /// `isinstance(object, class)`, when it is known: `class` (written as `class_expr`) is a
  /// class of the project, a builtin class, or a tuple of those.
  pub(in crate::infer) fn instance_of(&self, object: &Ty, class_expr: ExprId, class: &Ty) -> Option<bool> {
    // One of several objects: known when the answer is the same for each, and none of them
    // was taken on trust from an annotation.
    if let Ty::Union(members) = object {
      if members
        .iter()
        .any(|member| self.scope.heap.is_declared(member))
      {
        return None;
      }
      return same_for_each(
        members
          .iter()
          .map(|member| self.instance_of(member, class_expr, class)),
      );
    }
    // A dict of a class built on `dict`: an instance of that class and what it inherits from,
    // and of no class of the project.
    if let Some(own) = self.dict_class(object)
      && !matches!(class, Ty::Tuple(_))
    {
      return match (own?, class) {
        (_, Ty::Class { .. }) => Some(false),
        (Ty::Stub(own), Ty::Stub(stub)) => Some(own.id == stub.id || self.stdlib.inherits(own.id, stub.id)),
        _ => None,
      };
    }
    // A `dict` itself, against a class the standard library builds on `dict`: not one.
    if !self.scope.heap.is_declared(object)
      && matches!(self.load(object), Ty::Dict { .. })
      && let Ty::Stub(stub) = class
      && let Some(Ty::Stub(dict)) = self
        .stdlib
        .class_named("builtins", "dict")
        .map(|dict| self.stdlib.value(dict))
      && stub.id != dict.id
      && self.stdlib.inherits(stub.id, dict.id)
    {
      return Some(false);
    }
    let module = self.module;
    if let Expr::Tuple(items) = &module.exprs[class_expr] {
      let Ty::Tuple(tys) = class else {
        return None;
      };
      let each: Vec<Option<bool>> = items
        .iter()
        .zip(tys)
        .map(|(item, ty)| self.instance_of(object, *item, ty))
        .collect();
      return of_any(&each);
    }
    // A tuple of classes the module holds under a name it binds once, at its top level:
    // `isinstance(value, multi_types)`.
    if let (Expr::Name(name), Ty::Tuple(tys)) = (&module.exprs[class_expr], class)
      && let Some(items) = module_tuple(module, name)
      && items.len() == tys.len()
    {
      let each: Vec<Option<bool>> = items
        .iter()
        .zip(tys)
        .map(|(item, ty)| self.instance_of(object, *item, ty))
        .collect();
      return of_any(&each);
    }
    // A tuple of classes held as a value however it was made (joined from two paths, given
    // as an argument): an instance of any of them. Each is a class as a value, not a name.
    if let Ty::Tuple(tys) = class
      && !matches!(&module.exprs[class_expr], Expr::Name(name) if self.scope.lookup(name).is_none())
    {
      let each: Vec<Option<bool>> = tys
        .iter()
        .map(|ty| self.instance_of(object, class_expr, ty))
        .collect();
      return of_any(&each);
    }
    // A builtin class, written by its own name or held as a value (`basestring = str`).
    // Python 2's `basestring`, which every string is an instance of and nothing else, is
    // `str` here.
    let builtin_class: Option<&str> = match (&module.exprs[class_expr], class) {
      (Expr::Name(name), _)
        if self.scope.lookup(name).is_none() && !module.bound_names.contains(name) =>
      {
        Some(match name.as_str() {
          "basestring" => "str",
          name => name,
        })
      }
      (_, Ty::Stub(stub)) => stub
        .name
        .strip_prefix("builtins.")
        .filter(|name| BUILTIN_CLASSES.contains(name)),
      _ => None,
    };
    // Everything is an `object`, and every class a `type`.
    if let Some(name) = builtin_class {
      match (name, object) {
        ("object", _) => return Some(true),
        ("type", Ty::Class { .. }) => return Some(true),
        // A class is an instance of its metaclass, which derives from `type`, and never also
        // from one of these: each lays its instances out in a way `type` cannot share, and
        // Python refuses the metaclass (peewee's `isinstance(model, str)` for `'self'`).
        (name, Ty::Class { .. }) if BUILTIN_CLASSES.contains(&name) => return Some(false),
        _ => {}
      }
    }
    if let Some(known) = self.class_instance_of(object, class) {
      return Some(known);
    }
    // An object of a builtin class the checker holds as its stub's (a `bytes` literal, the
    // `slice` an object's `__getitem__` is handed), against a builtin class: that class, and
    // `int` for a `bool`.
    if let Ty::StubInstance(stub, _) = self.load(object)
      && let Some(own) = stub.name.strip_prefix("builtins.")
      && BUILTIN_CLASSES.contains(&own)
      && let Some(name) = builtin_class
      && BUILTIN_CLASSES.contains(&name)
    {
      return Some(own == name || (own == "bool" && name == "int"));
    }
    if matches!(self.load(object), Ty::Iterator(_) | Ty::View(_, crate::ty::ViewOf::Iterator(_))) {
      return self.iterator_instance_of(builtin_class, class);
    }
    // A value of a builtin type: never an instance of a class of the project, and an instance
    // of the builtin classes its type is.
    let builtin: Option<&[&str]> = match self.load(object) {
      Ty::None => Some(&["NoneType"]),
      Ty::Int(_) => Some(&["int"]),
      Ty::Bool(_) => Some(&["bool", "int"]),
      Ty::Float(_) => Some(&["float"]),
      Ty::Str(_) | Ty::StrAround(_) => Some(&["str"]),
      Ty::List(_, _) => Some(&["list"]),
      Ty::Tuple(_) | Ty::TupleOf(_) => Some(&["tuple"]),
      Ty::Dict { .. } => Some(&["dict"]),
      Ty::Set(SetKind::Set, ..) => Some(&["set"]),
      Ty::Set(SetKind::Frozen, ..) => Some(&["frozenset"]),
      Ty::Function { .. } => Some(&["function"]),
      Ty::Descriptor(DescriptorKind::Property(..), _) => Some(&["property"]),
      Ty::Descriptor(DescriptorKind::Static, _) => Some(&["staticmethod"]),
      Ty::Descriptor(DescriptorKind::Class, _) => Some(&["classmethod"]),
      Ty::BoundMethod { .. } => Some(&["method"]),
      // What `object()` gives.
      Ty::StubInstance(stub, _) if &*stub.name == "builtins.object" && !self.scope.heap.is_declared(object) => {
        Some(&["object"])
      }
      _ => None,
    };
    if let Some(builtin) = builtin {
      return self.builtin_instance_of(builtin, builtin_class, class_expr, class);
    }
    let made_as = self.class_of(object)?;
    // A class that says it is another (`__class__ = dict`, a proxy's `__class__` property):
    // `isinstance` believes it.
    if self.class_attribute(made_as, "__class__").is_some() {
      return None;
    }
    self.project_instance_of(object, made_as, builtin_class, class)
  }

  /// Whether a class is an instance of a class of the project, where that is told by what made it.
  fn class_instance_of(&self, object: &Ty, class: &Ty) -> Option<bool> {
    // A class, against a class of the project that is not a metaclass, nor inherits from
    // anything outside the project: never an instance of it.
    if let (Ty::Class { .. }, Ty::Class { id: other, .. }) = (object, class)
      && !self.classes[*other].checks_instances
      && !self.is_opaque(*other)
      && self.classes[*other]
        .mro
        .iter()
        .all(|base| !self.classes[*base].outside && !self.classes[*base].metatype)
    {
      return Some(false);
    }
    // A class, against a metaclass of the project: an instance of it if that is what made it.
    if let (Ty::Class { id: made, .. }, Ty::Class { id: metaclass, .. }) = (object, class)
      && self.classes[*metaclass].metatype
      && !self.classes[*metaclass].checks_instances
      && !self.classes[*made].outside
    {
      return Some(
        self.classes[*made]
          .metaclass
          .is_some_and(|made_by| self.classes[made_by].mro.contains(metaclass)),
      );
    }
    None
  }

  /// Whether an iterator (a generator, or what `iter`, `map`, `filter` and `zip` give) is an
  /// instance: of no builtin class but `object`, and not of an abstract class asking for a method a
  /// generator's type lacks, which every other iterator's type lacks too (`Sized`, `Sequence`:
  /// `__len__`).
  fn iterator_instance_of(&self, builtin_class: Option<&str>, class: &Ty) -> Option<bool> {
    if let Some(name) = builtin_class
      && BUILTIN_CLASSES.contains(&name)
    {
      return Some(false);
    }
    if let Ty::Stub(stub) = class
      && let Some(Ty::Stub(generator)) = self
        .stdlib
        .class_named("types", "GeneratorType")
        .map(|class| self.stdlib.value(class))
      && self.stdlib.lacks_abstract_of(generator.id, stub.id)
    {
      return Some(false);
    }
    None
  }

  /// Whether a value of a builtin type, of the classes `builtin`, is an instance: never of a class
  /// of the project, and of the builtin classes its type is.
  fn builtin_instance_of(
    &self,
    builtin: &[&str],
    builtin_class: Option<&str>,
    class_expr: ExprId,
    class: &Ty,
  ) -> Option<bool> {
    let module = self.module;
    if let Some(name) = builtin_class
      && (BUILTIN_CLASSES.contains(&name)
        || matches!(name, "property" | "staticmethod" | "classmethod"))
    {
      return Some(builtin.contains(&name));
    }
    match (class, &module.exprs[class_expr]) {
      // `None`, which no abstract class registers, as below, nor does one the project derives
      // from those claim it.
      (Ty::Class { id, .. }, _) if *builtin == ["NoneType"] && self.checks_as_abstract_only(*id) => Some(false),
      (Ty::Class { id, .. }, _) => (!self.classes[*id].checks_instances).then_some(false),
      // A class of `types`: what the interpreter makes functions, generators and modules
      // of. None is a base of a builtin type, nor an abstract class others register with.
      (Ty::Stub(stub), _) => match &*self.stdlib.get(stub.id) {
        StubItem::Class { source, name, .. } if source == "types" => {
          let name = name.rsplit('.').next().unwrap_or(name);
          Some(builtin.contains(&name))
        }
        // A class the builtin type's stub inherits from (`dict` from `Mapping`). One it does
        // not may still claim it, by registration or by what it defines.
        _ if builtin.iter().any(|name| {
          let Some(Ty::Stub(own)) = self
            .stdlib
            .class_named("builtins", name)
            .map(|class| self.stdlib.value(class))
          else {
            return false;
          };
          self.stdlib.inherits(own.id, stub.id)
        }) =>
        {
          Some(true)
        }
        // An abstract class that asks for no method, so of which a type is only by inheriting from it, which
        // is above, or by being registered.
        StubItem::Class { source, name, .. } if registers_only(source, name) => {
          Some(source == "numbers" && builtin.iter().any(|builtin| is_number(builtin, name)))
        }
        // A class made by `type` itself: only what inherits from it is one of its own, as no `ABCMeta`
        // (3.3.4) says otherwise. Not asked of the types some class of the library inherits from and the
        // checker holds the objects of as plain ones (a named tuple, an `OrderedDict`).
        StubItem::Class { .. }
          if builtin.iter().all(|name| {
            matches!(*name, "NoneType" | "bool" | "int" | "float" | "str" | "list" | "set" | "frozenset")
          }) && self.stdlib.metaclass_of(stub.id) == Some(None) =>
        {
          Some(false)
        }
        // `None`, whose class no abstract class registers: one of those only if its class
        // has every method the abstract class asks for (`collections.Iterator`, which
        // asks for `__next__`, is not one).
        _ if *builtin == ["NoneType"]
          && let Some(Ty::Stub(none)) = self
            .stdlib
            .class_named("types", "NoneType")
            .map(|class| self.stdlib.value(class))
          && self.stdlib.lacks_abstract_of(none.id, stub.id) =>
        {
          Some(false)
        }
        _ => None,
      },
      _ => None,
    }
  }

  /// Whether an object of `made_as`, a class of the project, is an instance.
  fn project_instance_of(
    &self,
    object: &Ty,
    made_as: ClassId,
    builtin_class: Option<&str>,
    class: &Ty,
  ) -> Option<bool> {
    // Inheriting from `dict`: an instance of it, and of what its stub inherits from.
    if self.classes[made_as].holds_dict {
      if builtin_class == Some("dict") {
        return Some(true);
      }
      if let Ty::Stub(stub) = class
        && let Some(Ty::Stub(own)) = self
          .stdlib
          .class_named("builtins", "dict")
          .map(|dict| self.stdlib.value(dict))
        && self.stdlib.inherits(own.id, stub.id)
      {
        return Some(true);
      }
    }
    let inherits_outside = self.classes[made_as]
      .mro
      .iter()
      .any(|base| self.classes[*base].outside);
    let only_the_projects = !inherits_outside && !self.is_opaque(made_as);
    match class {
      Ty::Class { id, .. } => self.is_instance_of(made_as, *id),
      // A class of the library, by the bases the class statements list. One declared to be of
      // the class may be of a subclass, which inherits from more.
      Ty::Stub(stub)
        if let Some(inherits) = self.inherits_library(made_as, stub.id)
          && (inherits || !self.scope.heap.is_declared(object)) =>
      {
        Some(inherits)
      }
      // A class of the library held as one of the project's (`threading.local`), or one it
      // inherits from.
      Ty::Stub(stub)
        if self
          .library_classes_inherited(made_as)
          .iter()
          .any(|own| *own == stub.id || self.stdlib.inherits(*own, stub.id)) =>
      {
        Some(true)
      }
      // A class of `types`, which is no base of a class built only from the project's.
      Ty::Stub(stub) if matches!(&*self.stdlib.get(stub.id), StubItem::Class { source, .. } if source == "types") => {
        only_the_projects.then_some(false)
      }
      // A builtin class, under its own name or held as a value.
      _ if builtin_class.is_some_and(|name| BUILTIN_CLASSES.contains(&name)) => {
        only_the_projects.then_some(false)
      }
      _ => None,
    }
  }
}
