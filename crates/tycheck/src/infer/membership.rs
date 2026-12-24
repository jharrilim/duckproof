//! Membership tests (`x in y`, language reference 6.10.2) and the value comparisons they rest
//! on (6.10.1), where what is compared is known: builtin values compare by value (`1 == 1.0 ==
//! True`, a string only with a string, `None` only with `None`, tuples and lists item by item);
//! an object is found where it is the item itself, and compares with another by its class's
//! `__eq__`, or by identity where neither class has one. What is not known says nothing.

use super::TyCheck;
use super::call::same_for_each;
use crate::ty::{ObjectKind, ObjectRef, Ty};

/// The answer for a group where any one that holds makes it hold (`True` if any item is found,
/// `False` if every item certainly is not).
fn any_of(answers: impl Iterator<Item = Option<bool>>) -> Option<bool> {
  let mut all_false = true;
  for answer in answers {
    match answer {
      Some(true) => return Some(true),
      Some(false) => {}
      None => all_false = false,
    }
  }
  all_false.then_some(false)
}

/// Of the builtin kinds of value that never compare equal to each other: which `ty` is.
#[derive(PartialEq)]
enum Kind {
  Number,
  Str,
  None,
  Sequence,
  Dict,
  Set,
}

/// How deep comparisons of what collections hold go, one inside another, before the answer is
/// taken not to be known.
const MAX_COMPARING: u32 = 32;

/// Builtin classes, by their stubs' names, each its own object at run time: none is another under a
/// second name (as `types.FunctionType` is the stubs' `function`).
const DISTINCT_CLASSES: &[&str] = &[
  "builtins.object",
  "builtins.type",
  "builtins.int",
  "builtins.float",
  "builtins.complex",
  "builtins.bool",
  "builtins.str",
  "builtins.bytes",
  "builtins.bytearray",
  "builtins.list",
  "builtins.tuple",
  "builtins.dict",
  "builtins.set",
  "builtins.frozenset",
  "builtins.range",
  "types.NoneType",
];

fn kind(ty: &Ty) -> Option<Kind> {
  Some(match ty {
    Ty::Int(_) | Ty::Float(_) | Ty::Bool(_) => Kind::Number,
    Ty::Str(_) | Ty::StrAround(_) => Kind::Str,
    Ty::None => Kind::None,
    // A list never equals a tuple, but each may equal another of its own.
    Ty::Tuple(_) | Ty::TupleOf(_) | Ty::List(..) => Kind::Sequence,
    Ty::Dict { .. } => Kind::Dict,
    Ty::Set(..) => Kind::Set,
    _ => return None,
  })
}

/// A number written out, as Python compares numbers: by value across `int`, `float`, `bool`.
enum Number {
  Int(i64),
  Float(f64),
}

fn number(ty: &Ty) -> Option<Number> {
  match ty {
    Ty::Int(Some(value)) => Some(Number::Int(*value)),
    Ty::Bool(Some(value)) => Some(Number::Int(i64::from(*value))),
    Ty::Float(Some(value)) => Some(Number::Float(*value)),
    _ => None,
  }
}

/// Whether two numbers are equal, as Python compares them: exactly, an `int` with a `float`
/// too, not by the nearest `float` to the `int` (`2**53 + 1 != 2.0**53`).
fn numbers_equal(a: Number, b: Number) -> bool {
  match (a, b) {
    (Number::Int(a), Number::Int(b)) => a == b,
    (Number::Float(a), Number::Float(b)) => a == b,
    (Number::Int(int), Number::Float(float)) | (Number::Float(float), Number::Int(int)) => {
      // Every `i64` is an `i128`, and so is a whole `float` of less than 2**127 in size.
      float.fract() == 0.0 && float.abs() < 1.0e38 && float as i128 == i128::from(int)
    }
  }
}

impl TyCheck<'_> {
  /// Whether `item` is `value`, or equals it, as a membership test asks (6.10.2): `None`
  /// where that is not known.
  pub(super) fn matches_member(&mut self, item: &Ty, value: &Ty) -> Option<bool> {
    if self.scope.heap.is_declared(item) || self.scope.heap.is_declared(value) {
      return None;
    }
    if self.comparing >= MAX_COMPARING {
      return None;
    }
    self.comparing += 1;
    let answer = self.compare_member(item, value);
    self.comparing -= 1;
    answer
  }

  fn compare_member(&mut self, item: &Ty, value: &Ty) -> Option<bool> {
    // The same object, exactly one.
    if let (Ty::Ref(a), Ty::Ref(b)) = (item, value)
      && a.id == b.id
      && !self.scope.heap.is_summary(*a)
    {
      return Some(true);
    }
    // One of several values: known when the answer is the same for each.
    if let Ty::Union(members) = item {
      let answers: Vec<Option<bool>> = members
        .clone()
        .iter()
        .map(|member| self.matches_member(member, value))
        .collect();
      return same_for_each(answers.into_iter());
    }
    if let Ty::Union(members) = value {
      let answers: Vec<Option<bool>> = members
        .clone()
        .iter()
        .map(|member| self.matches_member(item, member))
        .collect();
      return same_for_each(answers.into_iter());
    }
    // An object of a class of the project: its class's `__eq__`, or the other's reflected, or
    // else identity.
    let objects = (self.exact_instance(item), self.exact_instance(value));
    if objects.0.is_some() || objects.1.is_some() {
      return self.objects_equal(item, objects.0, value, objects.1);
    }
    let (held_item, held_value) = (self.load(item), self.load(value));
    match (&held_item, &held_value) {
      // Two classes compare as their metaclasses say (3.3.3.3); with neither defining a
      // comparison, as `type` does: by identity.
      (Ty::Class { id: a, .. }, Ty::Class { id: b, .. })
        if self.class_compares_by_identity(*a) && self.class_compares_by_identity(*b) =>
      {
        return self.identical(&held_item, &held_value);
      }
      // A class that compares by identity, and a builtin value or class, which compares by its
      // own `__eq__` with values of its kinds only: not equal.
      (Ty::Class { id, .. }, other) | (other, Ty::Class { id, .. })
        if self.class_compares_by_identity(*id)
          && (kind(other).is_some() || self.identical(&held_item, &held_value) == Some(false)) =>
      {
        return Some(false);
      }
      // Two classes of the standard library: `type`'s comparison, by identity, where that is
      // known.
      (Ty::Stub(a), Ty::Stub(b))
        if [a, b].iter().all(|stub| matches!(&*self.stdlib.get(stub.id), crate::stubs::StubItem::Class { .. })) =>
      {
        return self.identical(&held_item, &held_value);
      }
      (Ty::Function { id: a, .. }, Ty::Function { id: b, .. }) if a != b => return Some(false),
      (Ty::Module(a), Ty::Module(b)) => return Some(a == b),
      _ => {}
    }
    let (Some(a), Some(b)) = (kind(&held_item), kind(&held_value)) else {
      return None;
    };
    if a != b {
      return Some(false);
    }
    match a {
      Kind::Number => Some(numbers_equal(number(&held_item)?, number(&held_value)?)),
      Kind::Str => match (&held_item, &held_value) {
        (Ty::Str(Some(a)), Ty::Str(Some(b))) => Some(a == b),
        // Text known to start, or end, otherwise than the other's: not equal.
        (a, b) => {
          let ((a_start, a_end, _), (b_start, b_end, _)) = (a.str_ends()?, b.str_ends()?);
          let starts = a_start.starts_with(b_start) || b_start.starts_with(a_start);
          let ends = a_end.ends_with(b_end) || b_end.ends_with(a_end);
          (!starts || !ends).then_some(false)
        }
      },
      Kind::None => Some(true),
      Kind::Sequence => {
        let tuple = |ty: &Ty| matches!(ty, Ty::Tuple(_));
        if tuple(&held_item) != tuple(&held_value) {
          return Some(false);
        }
        let (items, others) = (self.items_of(item)?, self.items_of(value)?);
        if items.len() != others.len() {
          return Some(false);
        }
        let mut all = Some(true);
        for (item, other) in items.iter().zip(&others) {
          match self.matches_member(item, other) {
            Some(false) => return Some(false),
            Some(true) => {}
            None => all = None,
          }
        }
        all
      }
      Kind::Dict => {
        let ordered = |this: &Self, ty: &Ty| {
          matches!(ty, Ty::Ref(object) if this.dict_kind(*object)
            .is_some_and(|kind| kind.class == Some("collections.OrderedDict")))
        };
        let in_order = ordered(self, item) && ordered(self, value);
        self.dicts_equal(&held_item, &held_value, in_order)
      }
      // Two sets that hold the same, whatever the order: as dicts whose values are all equal.
      Kind::Set => self.dicts_equal(&held_item, &held_value, false),
    }
  }

  /// Whether two dicts are equal (6.10.1): they hold the same keys, and equal values under
  /// each. Known where each is known key by key, or known to be empty; a key one certainly
  /// holds and the other cannot is enough for them to differ. Two `OrderedDict`s are equal
  /// only with their keys in the same order too (Library Reference, `collections`).
  fn dicts_equal(&mut self, a: &Ty, b: &Ty, in_order: bool) -> Option<bool> {
    let entries = |dict: &Ty| -> Option<crate::ty::Entries> {
      match dict {
        Ty::Dict { key, .. } if **key == Ty::Never => Some(crate::ty::Entries::default()),
        Ty::Dict {
          entries: Some(entries),
          ..
        }
        | Ty::Set(_, _, Some(entries)) => Some((**entries).clone()),
        _ => None,
      }
    };
    let (a, b) = (entries(a)?, entries(b)?);
    // A key whose class decides what it equals may be equal to another key.
    if a.keys().chain(b.keys()).any(|key| key.compares_by_value()) {
      return None;
    }
    let mut all = Some(true);
    for (one, other) in [(&a, &b), (&b, &a)] {
      for (key, entry) in one {
        if !other.contains_key(key) {
          if entry.present {
            return Some(false);
          }
          all = None;
        }
      }
    }
    for (key, entry) in &a {
      let Some(other) = b.get(key) else {
        continue;
      };
      match self.matches_member(&entry.value, &other.value) {
        Some(false) if entry.present && other.present => return Some(false),
        Some(true) if entry.present && other.present => {}
        _ => all = None,
      }
    }
    if in_order && all == Some(true) && !a.keys().eq(b.keys()) {
      return Some(false);
    }
    all
  }

  /// The class of `ty` where it is exactly one object of a class of the project, known as it is
  /// (not given up on, nor standing for several).
  pub(super) fn exact_instance(&self, ty: &Ty) -> Option<usize> {
    let Ty::Ref(
      target @ ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      },
    ) = ty
    else {
      return None;
    };
    if self.scope.heap.is_summary(*target) || !matches!(self.load(ty), Ty::Instance { .. }) {
      return None;
    }
    Some(*class)
  }

  /// `item == value`, one of them (or both) an object of a class of the project: the first's
  /// class's `__eq__` of the project, called with the other, or else the second's, reflected;
  /// with neither defining one, identity, which two objects that are not the same do not share.
  fn objects_equal(
    &mut self,
    item: &Ty,
    item_class: Option<usize>,
    value: &Ty,
    value_class: Option<usize>,
  ) -> Option<bool> {
    let eq_of = |this: &Self, class: Option<usize>| class.map(|class| this.class_attribute(class, "__eq__").cloned());
    let (item_eq, value_eq) = (eq_of(self, item_class), eq_of(self, value_class));
    for (side, eq, other) in [(item, &item_eq, value), (value, &value_eq, item)] {
      if let Some(Some(found)) = eq {
        if !matches!(found, Ty::Function { .. }) {
          return None;
        }
        let answered = self.call_dunder(side, "__eq__", vec![other.clone()])?;
        return self.truthiness_of(&answered);
      }
    }
    // Neither side is of a class with an `__eq__`: a builtin value on the other side compares
    // by its own, which is not equal to an object of the project's.
    let neither = |eq: &Option<Option<Ty>>| matches!(eq, None | Some(None));
    if !neither(&item_eq) || !neither(&value_eq) {
      return None;
    }
    let other_known = |this: &Self, class: Option<usize>, ty: &Ty| {
      let held = this.load(ty);
      class.is_some()
        || kind(&held).is_some()
        || matches!(held, Ty::Class { id, .. } if this.class_compares_by_identity(id))
    };
    (other_known(self, item_class, item) && other_known(self, value_class, value)).then_some(false)
  }

  /// Whether `element` is in `container`, worked out item by item (6.10.2): a tuple, a list of
  /// items known, a `range`, or one of several of those; for a list or set whose items are not
  /// known one by one, only that no item can be it. `None` where it is not known.
  pub(super) fn contains_known(&mut self, container: &Ty, element: &Ty) -> Option<bool> {
    if self.scope.heap.is_declared(container) {
      return None;
    }
    if let Some(members) = self.members_of(container) {
      let found = super::collections::look_up(&members, element, &|key: &Ty| self.dict_key(key));
      return match found {
        Some(super::collections::Found::Present(_)) => Some(true),
        Some(super::collections::Found::Absent) => Some(false),
        _ => None,
      };
    }
    match self.load(container) {
      Ty::Union(members) => {
        let answers: Vec<Option<bool>> = members
          .iter()
          .map(|member| self.contains_known(member, element))
          .collect();
        same_for_each(answers.into_iter())
      }
      Ty::Tuple(_) | Ty::List(_, Some(_)) => {
        let items = self.items_of(container)?;
        let answers: Vec<Option<bool>> = items.iter().map(|item| self.matches_member(item, element)).collect();
        any_of(answers.into_iter())
      }
      Ty::Range(values) => {
        let answers: Vec<Option<bool>> = values
          .iter()
          .map(|value| self.matches_member(&Ty::Int(Some(*value)), element))
          .collect();
        any_of(answers.into_iter())
      }
      Ty::List(items, None) | Ty::Set(_, items, _) => self.absent_from(&items, element),
      _ => None,
    }
  }

  /// `Some(false)` where no value `elements` (an element type) allows can be `element`.
  pub(super) fn absent_from(&mut self, elements: &Ty, element: &Ty) -> Option<bool> {
    let members = match elements {
      Ty::Never => return Some(false),
      Ty::Union(members) => members.to_vec(),
      single => vec![single.clone()],
    };
    for member in &members {
      if self.matches_member(member, element) != Some(false) {
        return None;
      }
    }
    Some(false)
  }
}

impl TyCheck<'_> {
  /// Whether `==` and `!=` with class `class` are `type`'s, which compares by identity (6.10.1):
  /// its metaclass, as Python picks it (3.3.3.3), is `type` or `abc.ABCMeta`, or a metaclass of
  /// the project that inherits nothing else from outside it and has no `__eq__` or `__ne__`,
  /// neither in what its classes define nor written on them since, nor possibly given under a
  /// name not known.
  pub(super) fn class_compares_by_identity(&self, class: usize) -> bool {
    match &self.classes[class].made_by {
      Some(Ty::Stub(stub)) => matches!(&*stub.name, "builtins.type" | "abc.ABCMeta"),
      Some(Ty::Class { id: meta, .. }) => {
        let meta = *meta;
        self.classes[meta].metatype
          && !self.classes[meta].mro.iter().any(|base| self.classes[*base].set_by_name)
          && self.class_attribute(meta, "__eq__").is_none()
          && self.class_attribute(meta, "__ne__").is_none()
      }
      _ => false,
    }
  }

  /// Whether `==` with a value of this type is decided as it is when nothing defines how it
  /// compares (6.10.1): by identity for objects and classes, by value for builtin values. Not
  /// where an `__eq__` or `__ne__` of the project, or one nothing is known of, may answer.
  pub(super) fn compares_by_default(&self, ty: &Ty) -> bool {
    match self.load(ty) {
      Ty::Union(members) => members.iter().all(|member| self.compares_by_default(member)),
      Ty::Class { id, .. } => self.class_compares_by_identity(id),
      _ => !self.eq_is_hooked(ty),
    }
  }

  /// Whether looking a value of this type up as a key, in a dict or a set, runs nothing of
  /// the project's: hashing it and comparing it with `==` are what they are when nothing
  /// defines them (`object`'s and `type`'s, by identity, or a builtin value's own).
  pub(super) fn looked_up_by_default(&self, ty: &Ty) -> bool {
    match ty {
      Ty::Union(members) => members.iter().all(|member| self.looked_up_by_default(member)),
      Ty::Class { id, .. } => self.class_compares_by_identity(*id) && !self.metaclass_hooks(*id),
      Ty::Int(_) | Ty::Float(_) | Ty::Bool(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::None => true,
      Ty::Ref(object) if matches!(object.kind, crate::ty::ObjectKind::Instance(_)) => {
        // `eq_is_hooked` leaves out a class that is not known all through; what is left is
        // whether one of the project's classes defines `__hash__`.
        !self.eq_is_hooked(ty)
          && self.class_of(ty).is_some_and(|class| {
            self.classes[class]
              .mro
              .iter()
              .all(|base| !self.classes[*base].attrs.contains_key("__hash__"))
          })
      }
      _ => false,
    }
  }

  /// Whether `a` and `b` are the same object (6.10.3), where that is known: an object in the
  /// store is itself, exactly one, and not another unless one of them stands for several that
  /// may include it; it is never a string, a number, `None`, a class or a function; two classes
  /// or functions differ unless they are one made once. Equal strings and numbers need not be
  /// one object: not said.
  pub(super) fn identical(&self, a: &Ty, b: &Ty) -> Option<bool> {
    if let Ty::Union(members) = a {
      return same_for_each(members.iter().map(|member| self.identical(member, b)));
    }
    if let Ty::Union(members) = b {
      return same_for_each(members.iter().map(|member| self.identical(a, member)));
    }
    match (a, b) {
      (Ty::Ref(x), Ty::Ref(y)) => {
        let heap = &self.scope.heap;
        if x.id == y.id {
          return (!heap.is_summary(*x)).then_some(true);
        }
        if x.kind == y.kind && heap.may_be_one(*x, *y) {
          return None;
        }
        Some(false)
      }
      (Ty::Ref(_), other) | (other, Ty::Ref(_)) => match other {
        Ty::Str(_) | Ty::StrAround(_)
        | Ty::Int(_)
        | Ty::Float(_)
        | Ty::Bool(_)
        | Ty::None
        | Ty::Tuple(_)
        | Ty::TupleOf(_)
        | Ty::Range(_)
        | Ty::Class { .. }
        | Ty::Function { .. }
        | Ty::Module(_) => Some(false),
        _ => None,
      },
      (Ty::Class { id: x, .. }, Ty::Class { id: y, .. }) => match x == y {
        true => self.classes[*x].made_once.then_some(true),
        false => Some(false),
      },
      (Ty::Function { id: x, .. }, Ty::Function { id: y, .. }) => match x == y {
        true => self.functions[*x].made_once.then_some(true),
        false => Some(false),
      },
      (Ty::Class { .. } | Ty::Function { .. }, Ty::Class { .. } | Ty::Function { .. }) => Some(false),
      // A module's namespace, its `__dict__` (5.4.4): one object for each module.
      (Ty::Namespace(x), Ty::Namespace(y)) => Some(x == y),
      // A class of the standard library is one object. Two stub classes may still be one
      // (`types.FunctionType` is what `function` describes), and a class of the project is
      // never one of them.
      (Ty::Stub(x), Ty::Stub(y))
        if x.id == y.id
          && matches!(&*self.stdlib.get(x.id), crate::stubs::StubItem::Class { .. }) =>
      {
        Some(true)
      }
      // Two of the builtin classes every value the checker knows is of: each its own object.
      (Ty::Stub(x), Ty::Stub(y))
        if x.id != y.id && DISTINCT_CLASSES.contains(&&*x.name) && DISTINCT_CLASSES.contains(&&*y.name) =>
      {
        Some(false)
      }
      (Ty::Stub(stub), Ty::Class { .. }) | (Ty::Class { .. }, Ty::Stub(stub))
        if matches!(&*self.stdlib.get(stub.id), crate::stubs::StubItem::Class { .. }) =>
      {
        Some(false)
      }
      _ => None,
    }
  }
}
