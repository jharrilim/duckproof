//! Sets (Library Reference, "Set Types — set, frozenset"): which members one holds, what its
//! methods and operators do to them, and what sorting gives. The order members come in is never
//! known.

use std::cmp::Ordering;

use super::collections::{Found, KeyOf, added, look_up, put_entry, removed, take_entry, updated_entries};
use super::{TyCheck, ops};
use hir::{BinaryOp, CompareOp};
use crate::ty::{Entries, Entry, MAX_ENTRIES, SetKind, Ty, ViewOf};

/// Most items a sort asks its `key` of one by one.
const MAX_KEYED: usize = 32;

/// `entries` with `item` among them, certainly or perhaps. `None` where which it is is not known.
fn with_member(entries: &Entries, item: &Ty, present: bool, key_of: &KeyOf) -> Option<Entries> {
  let after = put_entry(Some(entries), item, &Ty::None, key_of)?.into_inner();
  if present {
    return Some(after);
  }
  Some(
    after
      .into_iter()
      .map(|(key, entry)| {
        let present = entries.get(&key).is_some_and(|held| held.present);
        (key, Entry { present, ..entry })
      })
      .collect(),
  )
}

/// The same members, each of which may be gone.
fn each_perhaps(members: &Entries) -> Entries {
  members
    .iter()
    .map(|(key, entry)| {
      let entry = Entry {
        value: entry.value.clone(),
        present: false,
      };
      (key.clone(), entry)
    })
    .collect()
}

/// What `a op b` holds for two sets, `op` one of `|`, `&`, `-` and `^`, of members known one by one
/// that are each equal only to themselves.
fn combined(op: BinaryOp, a: &Entries, b: &Entries) -> Entries {
  let mut made = Entries::default();
  let mut put = |key: &crate::ty::Key, present: bool| {
    let entry = Entry {
      value: Ty::None,
      present,
    };
    made.insert(key.clone(), entry);
  };
  for (key, entry) in a {
    let other = b.get(key).map(|other| other.present);
    match (op, other) {
      (BinaryOp::BitAnd, None) => {}
      (BinaryOp::BitAnd, Some(there)) => put(key, entry.present && there),
      (BinaryOp::BitOr, there) => put(key, entry.present || there == Some(true)),
      (_, None) => put(key, entry.present),
      (BinaryOp::Sub, Some(true)) => {}
      (BinaryOp::BitXor, Some(true)) if entry.present => {}
      _ => put(key, false),
    }
  }
  if matches!(op, BinaryOp::BitOr | BinaryOp::BitXor) {
    for (key, entry) in b {
      if !a.contains_key(key) {
        put(key, entry.present);
      }
    }
  }
  made
}

/// Whether each of `a` is in `b`, where that is known.
fn is_subset(a: &Entries, b: &Entries) -> Option<bool> {
  let mut all = Some(true);
  for (key, entry) in a {
    match b.get(key) {
      Some(other) if other.present => {}
      None if entry.present => return Some(false),
      _ => all = None,
    }
  }
  all
}

/// Whether nothing is in both, where that is known.
fn is_disjoint(a: &Entries, b: &Entries) -> Option<bool> {
  let shared: Vec<bool> = a
    .iter()
    .filter_map(|(key, entry)| b.get(key).map(|other| entry.present && other.present))
    .collect();
  match shared.contains(&true) {
    true => Some(false),
    false => shared.is_empty().then_some(true),
  }
}

/// Whether each member is equal only to itself, so that the same key is the same member and
/// different ones are not.
fn by_identity(members: &Entries) -> bool {
  !members.keys().any(crate::ty::Key::compares_by_value)
}

/// The operator a method of a set does the work of, whether it changes the set itself or not.
fn operator_of(method: &str) -> Option<(BinaryOp, bool)> {
  Some(match method {
    "union" => (BinaryOp::BitOr, false),
    "intersection" => (BinaryOp::BitAnd, false),
    "difference" => (BinaryOp::Sub, false),
    "symmetric_difference" => (BinaryOp::BitXor, false),
    "update" => (BinaryOp::BitOr, true),
    "intersection_update" => (BinaryOp::BitAnd, true),
    "difference_update" => (BinaryOp::Sub, true),
    "symmetric_difference_update" => (BinaryOp::BitXor, true),
    _ => return None,
  })
}

impl TyCheck<'_> {
  /// The members of the set `ty` is, where they are known: not of one that stands for several, nor of
  /// one taken on trust.
  pub(super) fn members_of(&self, ty: &Ty) -> Option<Entries> {
    if self.scope.heap.is_declared(ty) || self.stands_for_several(ty) {
      return None;
    }
    self.load(ty).members().cloned()
  }

  /// A set of what is put in it one after another, each with whether it certainly is; `elements` is
  /// what they are, for one whose members are not known one by one.
  pub(super) fn set_holding(&self, kind: SetKind, items: impl IntoIterator<Item = (Ty, bool)>, elements: Ty) -> Ty {
    match self.members_among(items) {
      Some(members) => Ty::set_of(kind, members),
      None => Ty::Set(kind, Box::new(elements), None),
    }
  }

  /// The members of a set these are put in.
  fn members_among(&self, items: impl IntoIterator<Item = (Ty, bool)>) -> Option<Entries> {
    let mut members = Entries::default();
    for (item, present) in items {
      members = with_member(&members, &item, present, &|key: &Ty| self.dict_key(key))?;
    }
    Some(members)
  }

  /// The members a set made of what going through `iterable` gives has, where they are known. Reading
  /// them runs nothing.
  pub(super) fn members_given(&self, iterable: &Ty) -> Option<Entries> {
    if self.scope.heap.is_declared(iterable) || self.stands_for_several(iterable) {
      return None;
    }
    let keys_of_dict = |dict: &Ty| -> Option<Entries> {
      if self.scope.heap.is_declared(dict) || self.stands_for_several(dict) {
        return None;
      }
      let entries = self.load(dict).entries()?.clone();
      let bare = |(key, entry): (crate::ty::Key, Entry)| {
        let entry = Entry {
          value: Ty::None,
          present: entry.present,
        };
        (key, entry)
      };
      Some(entries.into_iter().map(bare).collect())
    };
    if let Ty::View(dict, ViewOf::Keys) = iterable {
      return keys_of_dict(dict);
    }
    match self.load(iterable) {
      Ty::Set(_, _, members) => members.map(crate::ty::Shared::into_inner),
      Ty::Dict { .. } => keys_of_dict(iterable),
      Ty::Tuple(items) => self.members_among(items.into_iter().map(|item| (item, true))),
      Ty::List(_, Some(items)) => {
        self.members_among(items.into_inner().into_iter().map(|item| (item, true)))
      }
      held if held.holds_nothing() => Some(Entries::default()),
      _ => None,
    }
  }

  /// `a op b` for sets (`|`, `&`, `-`, `^`), as they are held. What `&` and `-` give is some of
  /// what `a` holds, whatever `b` does. It is of `a`'s type (Library Reference, "Set Types").
  pub(super) fn sets_combined(&self, op: BinaryOp, a: &Ty, b: &Ty) -> Ty {
    let (Ty::Set(kind, mine, _), Ty::Set(_, theirs, _)) = (a, b) else {
      return Ty::External;
    };
    let elements = match op {
      BinaryOp::BitAnd | BinaryOp::Sub => (**mine).clone(),
      _ => match (mine.key_names(), theirs.key_names()) {
        (Some(mine), Some(theirs)) => Ty::exact_strings(mine.into_iter().chain(theirs)),
        _ => Ty::union([(**mine).clone(), (**theirs).clone()]),
      },
    };
    self.combined_with(*kind, op, a.members(), b.members(), elements)
  }

  /// [`Self::sets_combined`], of the members of each.
  fn combined_with(&self, kind: SetKind, op: BinaryOp, a: Option<&Entries>, b: Option<&Entries>, elements: Ty) -> Ty {
    match (a, b) {
      (Some(a), Some(b)) if by_identity(a) && by_identity(b) => Ty::set_of(kind, combined(op, a, b)),
      // Those of either, whichever of two that may be equal is kept.
      (Some(a), Some(b)) if op == BinaryOp::BitOr => {
        let either = updated_entries(Some(a), Some(b)).map(crate::ty::Shared::into_inner);
        either.map_or(Ty::Set(kind, Box::new(elements), None), |either| Ty::set_of(kind, either))
      }
      (Some(a), _) if matches!(op, BinaryOp::BitAnd | BinaryOp::Sub) => {
        Ty::Set(kind, Box::new(elements), Some(crate::ty::Shared::new(each_perhaps(a))))
      }
      _ => Ty::Set(kind, Box::new(elements), None),
    }
  }

  /// A method of a set that is followed: what it gives, and what the set is then, if that changes.
  pub(super) fn set_method(
    &mut self,
    contents: &Ty,
    method: &str,
    args: &[Ty],
  ) -> Option<(Ty, Option<Ty>)> {
    let Ty::Set(kind, elem, members) = contents else {
      return None;
    };
    let kind = *kind;
    // Nothing changes a frozen one: it has no method that would.
    let changes = matches!(method, "add" | "pop" | "discard" | "remove" | "clear" | "update") || method.ends_with("_update");
    if kind == SetKind::Frozen && changes {
      return Some((Ty::External, None));
    }
    let members = members.as_deref();
    let key_of = |this: &Self, key: &Ty| this.dict_key(key);
    if let Some((op, in_place)) = operator_of(method) {
      let mut made = contents.clone();
      for other in args {
        made = self.combined_with_items(op, &made, other)?;
      }
      return Some(match in_place {
        true => (Ty::None, Some(made)),
        false => (self.alloc(made), None),
      });
    }
    Some(match (method, args) {
      ("add", [item]) => {
        let with = members.and_then(|members| with_member(members, item, true, &|key: &Ty| key_of(self, key)));
        let updated = match with {
          // What was put in with others gone (see `removed`) stays as it was held.
          Some(with) if with.values().all(|entry| entry.present) => Ty::set_of(kind, with),
          with => Ty::Set(kind, added(elem, item), with.map(crate::ty::Shared::new)),
        };
        (Ty::None, Some(updated))
      }
      ("pop", []) => {
        let left = members.map(|members| match members.len() {
          1 => Entries::default(),
          _ => each_perhaps(members),
        });
        let updated = match left {
          Some(left) if left.is_empty() => Ty::set_of(kind, left),
          left => Ty::Set(kind, removed(elem), left.map(crate::ty::Shared::new)),
        };
        (elem.read_element(), Some(updated))
      }
      ("discard" | "remove", [item]) => {
        // What it certainly does not hold is not taken out of it.
        let absent = members.is_some_and(|members| {
          matches!(look_up(members, item, &|key: &Ty| key_of(self, key)), Some(Found::Absent))
        });
        if absent {
          return Some((Ty::None, None));
        }
        let left = take_entry(members, item, &|key: &Ty| key_of(self, key));
        let updated = match left {
          Some(left) if left.values().all(|entry| entry.present) => Ty::set_of(kind, left.into_inner()),
          left => Ty::Set(kind, removed(elem), left),
        };
        (Ty::None, Some(updated))
      }
      ("clear", []) => (Ty::None, Some(Ty::set_of(kind, Entries::default()))),
      ("copy", []) => (self.alloc(contents.clone()), None),
      ("issubset" | "issuperset" | "isdisjoint", [other]) => {
        let other = self.readable(other).then(|| self.members_given(other))?;
        let known = match (members, other) {
          (Some(mine), Some(theirs)) if by_identity(mine) && by_identity(&theirs) => match method {
            "issubset" => is_subset(mine, &theirs),
            "issuperset" => is_subset(&theirs, mine),
            _ => is_disjoint(mine, &theirs),
          },
          _ => None,
        };
        (Ty::Bool(known), None)
      }
      _ => return None,
    })
  }

  /// The set `set`, as it is held, combined with what going through `other` gives. `None` where going
  /// through that may run code.
  fn combined_with_items(&mut self, op: BinaryOp, set: &Ty, other: &Ty) -> Option<Ty> {
    let Ty::Set(kind, elem, members) = set else {
      return None;
    };
    if !self.readable(other) {
      return None;
    }
    let given = self.members_given(other);
    let elements = match (op, self.load(other).holds_nothing()) {
      (BinaryOp::BitOr | BinaryOp::BitXor, false) => *added(elem, &self.elements_of(other)),
      (BinaryOp::BitOr | BinaryOp::BitXor, true) => (**elem).clone(),
      _ => *removed(elem),
    };
    Some(self.combined_with(*kind, op, members.as_deref(), given.as_ref(), elements))
  }

  /// Whether going through `ty` only reads it: a collection of Python's own.
  fn readable(&self, ty: &Ty) -> bool {
    matches!(
      self.load(ty),
      Ty::List(..) | Ty::Set(..) | Ty::Dict { .. } | Ty::Tuple(_) | Ty::TupleOf(_) | Ty::Str(_) | Ty::Range(_)
    ) || matches!(ty, Ty::View(_, part) if part.of_dict())
  }

  /// `set op= other`, on the set `held` (`set.__ior__` and the like).
  pub(super) fn set_changed_by(&mut self, op: BinaryOp, held: &Ty, other: &Ty) -> Option<Ty> {
    matches!(self.load(other), Ty::Set(..)).then(|| self.combined_with_items(op, held, other))?
  }

  /// `lhs <= rhs` and the like for two sets: whether one holds all the other does.
  pub(super) fn sets_compared(&self, op: CompareOp, lhs: &Ty, rhs: &Ty) -> Option<bool> {
    let (a, b) = match op {
      CompareOp::Lt | CompareOp::LtE => (self.members_of(lhs)?, self.members_of(rhs)?),
      CompareOp::Gt | CompareOp::GtE => (self.members_of(rhs)?, self.members_of(lhs)?),
      _ => return None,
    };
    if !by_identity(&a) || !by_identity(&b) {
      return None;
    }
    let within = is_subset(&a, &b);
    match op {
      CompareOp::LtE | CompareOp::GtE => within,
      // All of it, and something else besides.
      _ if within == Some(false) => Some(false),
      _ => match is_subset(&b, &a) {
        Some(true) => Some(false),
        Some(false) => within,
        None => None,
      },
    }
  }

  /// What sorting `items` gives, a list whose items are known (`ordered`) or the members of a set:
  /// by what `key` gives for each, if there is one, and last first with `reverse`. Those with equal
  /// keys stay in the order they were in (Library Reference, `sorted`), which a set's have none of.
  /// `None` where the order is not known.
  pub(super) fn sorted_by(
    &mut self,
    items: Vec<Ty>,
    ordered: bool,
    key: Option<&Ty>,
    reverse: Option<&Ty>,
  ) -> Option<Vec<Ty>> {
    let reversed = match reverse {
      None => false,
      Some(reverse) => reverse.truthiness()?,
    };
    let key = key.filter(|key| **key != Ty::None);
    let keys = match key {
      None => items.clone(),
      Some(_) if items.len() > MAX_KEYED => return None,
      Some(key) => {
        let mut keys = Vec::new();
        for item in &items {
          // Only what it gives is asked: what it does is seen where it is called for any of
          // them.
          let before = self.scope.clone();
          let given = self.in_condition(|this| this.quietly(|this| this.call_with(key, vec![item.clone()])));
          self.scope = before;
          keys.push(given);
        }
        keys
      }
    };
    let mut order: Vec<usize> = (0..items.len()).collect();
    for (at, one) in keys.iter().enumerate() {
      for other in &keys[at + 1..] {
        match ops::ordering(one, other)? {
          Ordering::Equal if !ordered => return None,
          _ => {}
        }
      }
    }
    order.sort_by(|a, b| {
      let compared = ops::ordering(&keys[*a], &keys[*b]).unwrap_or(Ordering::Equal);
      if reversed { compared.reverse() } else { compared }
    });
    Some(order.into_iter().map(|at| items[at].clone()).collect())
  }

  /// What sorting `iterable` goes through, item by item, and whether they are in an order that is
  /// known: a list's or tuple's items, or a set's members where each is certainly there and equal
  /// only to itself.
  pub(super) fn to_sort(&self, iterable: &Ty) -> Option<(Vec<Ty>, bool)> {
    if let Some(items) = self.items_of(iterable) {
      return Some((items, true));
    }
    let members = self.members_of(iterable)?;
    let certain = members.len() <= MAX_ENTRIES
      && Ty::distinct_keys(&members)
      && members.values().all(|entry| entry.present);
    certain.then(|| (members.keys().map(crate::ty::Key::ty).collect(), false))
  }
}
