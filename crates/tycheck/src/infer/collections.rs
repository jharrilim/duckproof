//! Lists, tuples, sets and dicts.
//!
//! Tuples are tracked element by element. The mutable collections are tracked by the join of
//! everything put into them, and never by length. What one holds is in the store, so a change
//! made through one name is seen through every other name for the same object.

use crate::ty::SetKind;
use crate::infer::IteratedKind;
use diagnostics::{Rule, TextRange};
use hir::{Expr, ExprId};

use super::TyCheck;
use crate::scope::Cause;
use crate::ty::ViewOf;
use crate::ty::{Entries, Entry, Key, MAX_ENTRIES, ObjectKind, ObjectRef, Shared, Ty, still_known};

impl TyCheck<'_> {
  /// The items of `value`, in order, when they are known: a tuple's, or a list's.
  pub(super) fn items_of(&self, value: &Ty) -> Option<Vec<Ty>> {
    match self.load(value) {
      Ty::Tuple(items) => Some(items),
      Ty::List(_, Some(items)) => Some(items.into_inner()),
      _ => None,
    }
  }

  /// The dict that `ty` holds, when it is an object of a class that inherits from `dict` (see
  /// [`super::ClassInfo::holds_dict`]) and `name` is something `dict` has that neither the
  /// object nor the project's classes it is built from define: what `dict` does under the name
  /// is done to that dict. `None` where any of that is not certain.
  pub(super) fn held_dict_for(&self, ty: &Ty, name: &str) -> Option<Ty> {
    // Read from the store as it is: asking this relies on nothing.
    let Ty::Instance { class, attrs, .. } = self.scope.heap.load(ty) else {
      return None;
    };
    if !self.classes[class].holds_dict
      || !self.reads_plainly(class)
      || self.class_attribute(class, name).is_some()
      // A key it does not hold is asked of `__missing__`.
      || (name == "__getitem__" && self.class_attribute(class, "__missing__").is_some())
      || (!super::is_dunder(name) && attrs.contains_key(name))
      || !self.dict_has(name)
    {
      return None;
    }
    let held = attrs.get(super::HELD_DICT)?;
    held.without_absent().is_none().then(|| held.clone())
  }

  /// Whether a `dict` has `name`, as typeshed's stub for it says.
  pub(super) fn dict_has(&self, name: &str) -> bool {
    let Some(crate::stubs::StubItem::Class { source, class, .. }) =
      self.stdlib.class_named("builtins", "dict")
    else {
      return false;
    };
    !matches!(
      self.stdlib.instance_member(&source, class, name),
      crate::stubs::InstanceMember::Missing
    )
  }

  /// The key a dict is followed under that `ty` is, if it is one: a string written out, a
  /// class, `None`, or an instance that is exactly one object. One that stands for several may
  /// be any of them, and is not.
  pub(super) fn dict_key(&self, ty: &Ty) -> Option<Key> {
    match ty {
      Ty::Ref(
        object @ ObjectRef {
          kind: ObjectKind::Instance(_),
          ..
        },
      ) if !self.scope.heap.is_summary(*object) => {
        Some(Key::Object(*object, self.compares_by_identity(ty)))
      }
      ty => Key::of(ty),
    }
  }

  /// Whether instance `ty` is equal only to itself: neither its class nor a class it inherits
  /// from defines `__eq__` or, in Python 2, `__cmp__`, and none was decorated (`@dataclass`
  /// writes an `__eq__` that is not seen) or changed in a way that is not followed.
  fn compares_by_identity(&self, ty: &Ty) -> bool {
    let Some(class) = self.class_of(ty) else {
      return false;
    };
    self.defines_operator(ty, "__eq__") == Some(false)
      && self.defines_operator(ty, "__cmp__") == Some(false)
      && self.classes[class].mro.iter().all(|base| {
        let info = &self.classes[*base];
        !info.decorated && !info.replaced && !info.handed_on && !info.changed_in_project
      })
  }
}

/// Element type of a collection display with these items; `Never` when empty.
pub(super) fn element_of(items: Vec<Ty>) -> Ty {
  if items.is_empty() {
    Ty::Never
  } else {
    Ty::union(items)
  }
}

/// One of a collection's values, or `other`. With nothing in the collection it is `other`.
fn either(value: &Ty, other: Ty) -> Ty {
  match value {
    Ty::Never => other,
    value => Ty::union([value.clone(), other]),
  }
}

/// Whether a dict whose keys are of type `keys` certainly lacks `wanted`: a string or number
/// written out, which is none of the ones it may hold. A key of another kind may be equal to
/// it all the same (`1 == 1.0 == True`).
fn certainly_absent(keys: &Ty, wanted: &Ty) -> bool {
  match (keys, wanted) {
    (Ty::Never, _) => true,
    (Ty::Int(Some(key)), Ty::Int(Some(wanted))) => key != wanted,
    (keys, wanted @ (Ty::Str(Some(_)) | Ty::Class { .. })) => {
      let wanted = Key::of(wanted);
      keys
        .key_names()
        .is_some_and(|names| wanted.is_some_and(|wanted| !names.contains(&wanted)))
    }
    _ => false,
  }
}

/// What a dict followed key by key holds under a key.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Found {
  /// Nothing: the key is none of those it holds.
  Absent,
  /// This, under a key it certainly holds.
  Present(Ty),
  /// This, if the key is there at all.
  Maybe(Ty),
}

/// How a value is a key a dict is followed under, if it is one: `Key::of`, and an object that is
/// exactly one (see [`TyCheck::dict_key`]).
pub(super) type KeyOf<'a> = dyn Fn(&Ty) -> Option<Key> + 'a;

/// The keys `key` may be, one by one, if each is one a dict is followed under.
fn keys_of(key: &Ty, key_of: &KeyOf) -> Option<Vec<Key>> {
  match key {
    Ty::Never => Some(Vec::new()),
    Ty::Union(members) => members.iter().map(key_of).collect(),
    key => key_of(key).map(|key| vec![key]),
  }
}

/// What `entries` hold under `key`, if that can be told: the key is a string written out, or
/// one of a few. A key of another kind may be equal to one of them all the same.
pub(super) fn look_up(entries: &Entries, key: &Ty, key_of: &KeyOf) -> Option<Found> {
  // Nothing is in a dict that holds nothing.
  if entries.is_empty() {
    return Some(Found::Absent);
  }
  // The keys it may be. `None`, a number or a bool is equal to none of the strings and
  // classes, but may be to an object that decides what it is equal to.
  let members = match key {
    Ty::Union(members) => &members[..],
    key => std::slice::from_ref(key),
  };
  let mut names = Vec::new();
  let mut values = Vec::new();
  let mut all_present = true;
  for member in members {
    match member {
      Ty::Int(_) | Ty::Float(_) | Ty::Bool(_) => {
        all_present = false;
        values.extend(
          entries
            .iter()
            .filter(|(name, _)| name.compares_by_value())
            .map(|(_, entry)| entry.value.clone()),
        );
      }
      member => names.push(key_of(member)?),
    }
  }
  for name in &names {
    match entries.get(name) {
      Some(entry) => {
        values.push(entry.value.clone());
        all_present &= entry.present;
      }
      // Not one of its keys, but perhaps equal to one.
      None => {
        all_present = false;
        values.extend(
          entries
            .iter()
            .filter(|(other, _)| name.may_equal(other))
            .map(|(_, entry)| entry.value.clone()),
        );
      }
    }
  }
  Some(match (values.is_empty(), all_present) {
    (true, _) => Found::Absent,
    (false, true) => Found::Present(Ty::union(values)),
    (false, false) => Found::Maybe(Ty::union(values)),
  })
}

/// The entries of a dict after `value` was put under `key`. Under a string written out, it is
/// there now with that value; under one of a few, each may be the one. Under any other key,
/// what the dict holds is no longer known key by key. A key the dict may take to be the same
/// as this one may now hold the value too.
pub(super) fn put_entry(
  entries: Option<&Entries>,
  key: &Ty,
  value: &Ty,
  key_of: &KeyOf,
) -> Option<Shared<Entries>> {
  let mut entries = entries?.clone();
  let names = keys_of(key, key_of)?;
  for (other, entry) in entries.iter_mut() {
    if names.iter().any(|name| name.may_equal(other)) {
      entry.value = entry.value.join(value);
    }
  }
  match names.as_slice() {
    [name] => {
      let entry = Entry {
        value: value.clone(),
        present: true,
      };
      entries.insert(name.clone(), entry);
    }
    names => {
      for name in names {
        match entries.get_mut(name) {
          Some(entry) => entry.value = entry.value.join(value),
          None => {
            let entry = Entry {
              value: value.clone(),
              present: false,
            };
            entries.insert(name.clone(), entry);
          }
        }
      }
    }
  }
  (entries.len() <= MAX_ENTRIES).then(|| Shared::new(entries))
}

/// The entries of a dict after what it held under `key` was taken out: under a string written
/// out, it is gone; under anything else, any of them may be, as may any the dict may take to
/// be the same key.
pub(super) fn take_entry(entries: Option<&Entries>, key: &Ty, key_of: &KeyOf) -> Option<Shared<Entries>> {
  let mut entries = entries?.clone();
  let names = keys_of(key, key_of);
  if let Some([name]) = names.as_deref() {
    entries.shift_remove(name);
  }
  for (other, entry) in entries.iter_mut() {
    if names
      .as_ref()
      .is_none_or(|names| names.iter().any(|name| name == other || name.may_equal(other)))
    {
      entry.present = false;
    }
  }
  Some(Shared::new(entries))
}

/// The entries of a dict after it was updated with one holding `other`: what that certainly
/// holds replaces what was there, and what it may hold may, as it may under a key the dict may
/// take to be the same.
pub(super) fn updated_entries(
  entries: Option<&Entries>,
  other: Option<&Entries>,
) -> Option<Shared<Entries>> {
  let mut entries = entries?.clone();
  for (name, entry) in other? {
    for (existing, held) in entries.iter_mut() {
      if name.may_equal(existing) {
        held.value = held.value.join(&entry.value);
      }
    }
    match entries.get_mut(name) {
      Some(existing) if !entry.present => existing.value = existing.value.join(&entry.value),
      _ if entry.present => {
        entries.insert(name.clone(), entry.clone());
      }
      _ => {
        let entry = Entry {
          value: entry.value.clone(),
          present: false,
        };
        entries.insert(name.clone(), entry);
      }
    }
  }
  (entries.len() <= MAX_ENTRIES).then(|| Shared::new(entries))
}

/// Whether a key `key` may be `name`, where which key it is is not known.
fn may_be_key(key: &Ty, name: &Key) -> bool {
  match key {
    Ty::Never => false,
    Ty::Union(members) => members.iter().any(|member| may_be_key(member, name)),
    Ty::Declared(inner) => may_be_key(inner, name),
    // Equal to nothing but another of their kind.
    Ty::Int(_)
    | Ty::Float(_)
    | Ty::Bool(_)
    | Ty::Tuple(_)
    | Ty::TupleOf(_)
    | Ty::Function { .. }
    | Ty::BoundMethod { .. } => false,
    Ty::Str(None) => matches!(name, Key::Str(_)),
    Ty::StrAround(around) => name.name().is_some_and(|name| {
      name.len() >= around.start.len().max(around.end.len())
        && name.starts_with(&around.start)
        && name.ends_with(&around.end)
    }),
    key => Key::of(key).is_none_or(|key| key == *name),
  }
}

/// What a dict holds under `key`, as far as it is known: key by key, or under the keys it is
/// still known by where it may hold others.
pub(super) fn find(dict: &Ty, key: &Ty, key_of: &KeyOf) -> Option<Found> {
  let Ty::Dict { entries, known, .. } = dict else {
    return None;
  };
  if let Some(entries) = entries {
    return look_up(entries, key, key_of);
  }
  // Any key that is not among them may be there all the same.
  let known = known.as_deref()?;
  let held: Option<Vec<&Entry>> = keys_of(key, key_of)?.iter().map(|name| known.get(name)).collect();
  let held = held.filter(|held| !held.is_empty())?;
  let value = Ty::union(held.iter().map(|entry| entry.value.clone()));
  Some(match held.iter().all(|entry| entry.present) {
    true => Found::Present(value),
    false => Found::Maybe(value),
  })
}

/// What a dict holds key by key after `value` was put under `key`, and, where that is no longer
/// all it may hold, what it is still known to (see [`Ty::Dict`]).
pub(super) fn put_in(
  entries: Option<&Entries>,
  known: Option<&Entries>,
  key: &Ty,
  value: &Ty,
  key_of: &KeyOf,
) -> (Option<Shared<Entries>>, Option<Shared<Entries>>) {
  match put_entry(entries, key, value, key_of) {
    Some(entries) => (Some(entries), None),
    None => (None, put_known(entries.or(known), key, value, key_of)),
  }
}

/// What a dict is still known to hold after `value` was put under `key`, where `held` is what it
/// was known to. No key goes (7.2): under each but `key`, it holds what it did, and under one
/// that `key` may be, that or `value`.
fn put_known(held: Option<&Entries>, key: &Ty, value: &Ty, key_of: &KeyOf) -> Option<Shared<Entries>> {
  let mut known = without_objects(held);
  let names = keys_of(key, key_of);
  for (other, entry) in known.iter_mut() {
    let same = match &names {
      Some(names) => names.iter().any(|name| name == other || name.may_equal(other)),
      None => may_be_key(key, other),
    };
    if same {
      entry.value = *replaced(&entry.value, value);
    }
  }
  if let Some([name]) = names.as_deref()
    && !matches!(name, Key::Object(..))
  {
    let entry = Entry {
      value: value.clone(),
      present: true,
    };
    known.insert(name.clone(), entry);
  }
  still_known(known)
}

/// What a dict that may hold other keys too can be known by: not an object, which another key
/// may be equal to.
fn without_objects(held: Option<&Entries>) -> Entries {
  held
    .into_iter()
    .flatten()
    .filter(|(name, _)| !matches!(name, Key::Object(..)))
    .map(|(name, entry)| (name.clone(), entry.clone()))
    .collect()
}

/// What `dict` is still known to hold after it was updated with `other`, where that is not known
/// key by key (see [`updated_entries`]): no key goes, and under one `other` may hold too, it
/// holds what it did or what `other` does.
pub(super) fn updated_known(dict: &Ty, other: &Ty) -> Option<Shared<Entries>> {
  let (
    Ty::Dict { entries, known, .. },
    Ty::Dict {
      key: other_key,
      value: other_value,
      entries: other_entries,
      known: other_known,
    },
  ) = (dict, other)
  else {
    return None;
  };
  let mut held = without_objects(entries.as_deref().or(known.as_deref()));
  let given = other_entries.as_deref().or(other_known.as_deref());
  for (name, entry) in held.iter_mut() {
    for (_, other) in given.into_iter().flatten().filter(|(key, _)| key.may_equal(name)) {
      entry.value = *replaced(&entry.value, &other.value);
    }
    match given.and_then(|given| given.get(name)) {
      Some(other) if other.present => *entry = other.clone(),
      Some(other) => entry.value = entry.value.join(&other.value),
      None if other_entries.is_none() && may_be_key(other_key, name) => {
        entry.value = *replaced(&entry.value, other_value);
      }
      None => {}
    }
  }
  for (name, entry) in given.into_iter().flatten() {
    if entry.present && !matches!(name, Key::Object(..)) && !held.contains_key(name) {
      held.insert(name.clone(), entry.clone());
    }
  }
  still_known(held)
}

/// What a dict is still known to hold after what it held under `key` was taken out.
fn taken_from_known(known: Option<&Entries>, key: &Ty, key_of: &KeyOf) -> Option<Shared<Entries>> {
  let mut known = known?.clone();
  let names = keys_of(key, key_of);
  if let Some([name]) = names.as_deref() {
    known.shift_remove(name);
  }
  for (other, entry) in known.iter_mut() {
    entry.present &= match &names {
      Some(names) => !names.iter().any(|name| name == other || name.may_equal(other)),
      None => !may_be_key(key, other),
    };
  }
  still_known(known)
}

/// Where index `index` is in a sequence of `len` items, counting from the end if it is less than
/// nought; `None` if it is out of range.
pub(super) fn position(len: usize, index: i64) -> Option<usize> {
  let len = i64::try_from(len).ok()?;
  let at = if index < 0 { len + index } else { index };
  (0..len)
    .contains(&at)
    .then(|| usize::try_from(at).ok())
    .flatten()
}

/// What a sequence of `item` gives for an index that may be a number or a slice: a lost value (see
/// [`Ty::lost`]) that may be an item, or a sequence of them.
fn item_or_slice(item: &Ty) -> Ty {
  if !item.reaches_state() {
    return Ty::External;
  }
  let members = match item {
    Ty::Union(members) => &members[..],
    one => std::slice::from_ref(one),
  };
  // Not a sequence of sequences, and so on without end, where what this gives is put back in.
  let nested = members.iter().any(|member| matches!(member, Ty::TupleOf(_)));
  let slice = (!nested).then(|| Ty::TupleOf(Box::new(item.clone())));
  Ty::union([item.clone()].into_iter().chain(slice).chain([Ty::External]))
}

/// The class of the object `a:b:c` in a subscript makes.
const SLICE: &str = "builtins.slice";

/// Element type after adding `item` to a collection of `elem`.
pub(super) fn added(elem: &Ty, item: &Ty) -> Box<Ty> {
  Box::new(Ty::union([elem.clone(), item.clone()]))
}

/// Element type after something was removed from a collection. Of several kinds of element, a
/// whole kind may now be gone, and what is not there must not be reported on: what is left is
/// one of them, taken on trust (see [`on_trust`]). Of one kind, what is left, if anything, is of
/// that kind. That nothing may be left is not in the type, which says nothing of how many
/// elements there are (see `ELEMENT_NOTE`): peewee's `self.stack.pop()` is the `State` its
/// `__call__` pushed.
pub(super) fn removed(elem: &Ty) -> Box<Ty> {
  Box::new(match elem {
    // Strings are one kind: which of them is left is not known, but a string is.
    Ty::Union(members) if members.iter().all(|member| matches!(member, Ty::Str(_) | Ty::StrAround(_))) => {
      Ty::Str(None)
    }
    Ty::Union(_) => on_trust(elem),
    elem => elem.clone(),
  })
}

/// The dict that holds `entries`, where that is known and they say all of what it holds: followed
/// key by key, no kind of key or value is left over from what was taken out.
#[allow(clippy::type_complexity)]
fn holding_just(entries: Option<Shared<Entries>>) -> Result<Ty, Option<Shared<Entries>>> {
  match entries {
    Some(entries) if !entries.keys().any(|key| matches!(key, Key::Object(..))) => Ok(Ty::dict_of(entries.into_inner())),
    entries => Err(entries),
  }
}

/// Kinds of element of which a whole kind may be gone: each element is one of them, but not
/// each is certainly there, so what rests on one being there is not proven. Held as taken on
/// trust, as a declared value is, which keeps the objects among them as they are: they are
/// still in the collection, or were, and nothing not followed has them.
fn on_trust(kinds: &Ty) -> Ty {
  let marked = |member: &Ty| match member.undeclared_member() {
    unknown @ (Ty::External | Ty::Never) => unknown,
    known => Ty::Declared(Box::new(known)),
  };
  // Each on its own, as a declared value that may be several things is: a test (`is None`) tells
  // them apart.
  match kinds {
    Ty::Union(members) => Ty::union(members.iter().map(marked)),
    other => marked(other),
  }
}

/// Element type after an element of a collection of `elem` was replaced by `item`. The
/// collection is not empty, but with several kinds of element a whole kind may now be gone.
fn replaced(elem: &Ty, item: &Ty) -> Box<Ty> {
  let elements = added(elem, item);
  Box::new(match *elements {
    // Strings are one kind: which of them is left is not known, but a string is.
    Ty::Union(members) if members.iter().all(|member| matches!(member, Ty::Str(_) | Ty::StrAround(_))) => {
      Ty::Str(None)
    }
    Ty::Union(_) => on_trust(&elements),
    elements => elements,
  })
}

impl<'m> TyCheck<'m> {
  pub(super) fn infer_subscript(&mut self, object: &Ty, index: &Ty, span: TextRange) -> Ty {
    // `globals()["name"]`: what the module's name holds.
    if let Ty::Namespace(name) = object {
      return self.namespace_item(name, index);
    }
    // A value that may be several things gives whatever each of them gives. `None` gives
    // nothing: that path ends. An instance among them would run its `__getitem__`, which
    // must not be taken to have run if it is one of the others; that is left to the fallback.
    if let Ty::Union(members) = object {
      let several: Vec<&Ty> = members.iter().filter(|m| **m != Ty::None).collect();
      // Nor does an empty list or tuple: any index is past its end.
      let mut members = several.clone();
      members.retain(|member| !matches!(self.load(member), held @ (Ty::List(..) | Ty::Tuple(_)) if held.holds_nothing()));
      if members.is_empty() {
        members = several;
      }
      // Only one thing it can be, on the path that goes on.
      if let [only] = members.as_slice() {
        return self.infer_subscript(only, index, span);
      }
      if members.iter().all(|m| m.instance_class().is_none()) {
        let results = members
          .into_iter()
          .map(|member| self.quietly(|this| this.infer_subscript(member, index, span)));
        return Ty::union(results.collect::<Vec<Ty>>());
      }
    }
    // `object[part]` with `part` a slice is `object[a:b]` with its bounds (6.3.3).
    if let Some(bounds) = self.bounds_held(index)
      && !matches!(object, Ty::Class { .. })
    {
      return self.sliced(object, &bounds, span);
    }
    // A dict hashes the key it is given, and compares it with those it holds. An index that
    // is not a number is asked for one.
    if index.instance_class().is_some() && self.class_of(object).is_none() {
      if matches!(self.load(object), Ty::Dict { .. }) {
        self.hashed(index);
      } else {
        self.used_unseen(index);
      }
    }
    // `Class[item]` runs the class's `__class_getitem__`.
    if let Ty::Class { id, .. } = object
      && let Some(Ty::Function { id: hook, .. }) = self.class_attribute(*id, "__class_getitem__")
    {
      let hook = *hook;
      self.run_unseen(hook);
      self.escape(index);
      return Ty::External;
    }
    let held = self.load(object);
    // An object of a stub class: what its `__getitem__` declares it gives. A key it is given
    // is handed to code not followed, unless all a mapping would do with it is hash it and
    // compare it: a value, or a class whose metaclass leaves that to `type`.
    if let Ty::StubInstance(stub, arguments) = held.undeclared().0 {
      let only_hashed = match index {
        Ty::Int(_) | Ty::Float(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::Bool(_) | Ty::None => true,
        Ty::Class { id, .. } => self.classes[*id].metaclass.is_none_or(|metaclass| {
          self.classes[metaclass].mro.iter().all(|class| {
            let attrs = &self.classes[*class].attrs;
            !attrs.contains_key("__hash__") && !attrs.contains_key("__eq__")
          })
        }),
        _ => false,
      };
      if !only_hashed {
        self.escape(index);
      }
      return self
        .stub_method_returns(stub, arguments, "__getitem__")
        .declared_deep();
    }
    match (&held, index) {
      (Ty::List(_, Some(items)), Ty::Int(Some(index)))
        if position(items.len(), *index).is_some() =>
      {
        items[position(items.len(), *index).unwrap_or_default()].clone()
      }
      // An index past the end of a list followed item by item: `IndexError`. Not of a list that
      // stands for several, nor one taken on trust, nor in a generator that runs later, when the
      // list may have grown.
      (Ty::List(_, Some(items)), Ty::Int(Some(index)))
        if self.running_later == 0
          && matches!(object, Ty::Ref(list) if !self.scope.heap.is_summary(*list))
          && !self.scope.heap.is_declared(object) =>
      {
        self.error(
          Rule::IndexOutOfRange,
          format!("index {index} is out of range for `{}`", self.show(object)),
          span,
        );
        Ty::Error
      }
      (Ty::List(elem, _), Ty::Int(_)) => elem.read_element(),
      (Ty::Tuple(items), Ty::Int(Some(index))) => {
        let len = items.len() as i64;
        let position = if *index < 0 { len + index } else { *index };
        match usize::try_from(position).ok().and_then(|i| items.get(i)) {
          Some(item) => item.clone(),
          None => {
            self.error(
              Rule::IndexOutOfRange,
              format!("index {index} is out of range for `{}`", self.show(object)),
              span,
            );
            Ty::Error
          }
        }
      }
      (Ty::Tuple(items), Ty::Int(None)) => Ty::union(items.iter().cloned()),
      // An item, or `IndexError`.
      (Ty::TupleOf(item), Ty::Int(_)) => (**item).clone(),
      // A `defaultdict`, for a key it may not hold: what its factory gives, kept under the key.
      (dict @ Ty::Dict { value, .. }, index)
        if let Ty::Ref(target) = object
          && let Some(factory) = self.dict_kind(*target).and_then(|kind| kind.factory)
          && !matches!(
            find(dict, index, &|key: &Ty| self.dict_key(key)),
            Some(Found::Present(_))
          ) =>
      {
        let held = match find(dict, index, &|key: &Ty| self.dict_key(key)) {
          Some(Found::Maybe(value)) => Some(value),
          Some(_) => None,
          None => (**value != Ty::Never).then(|| value.read_element()),
        };
        let made = self.call_factory(&factory);
        self.keep_default(*target, index, &made);
        match held {
          Some(held) => Ty::union([held, made]),
          None => made,
        }
      }
      (dict @ Ty::Dict { .. }, index)
        if let Some(Found::Present(value) | Found::Maybe(value)) = find(dict, index, &|key: &Ty| self.dict_key(key)) =>
      {
        value
      }
      // A key a dict followed key by key certainly does not hold: `KeyError`. Not of a dict
      // that stands for several, nor one taken on trust from an annotation, nor in a generator
      // that runs later, when the dict may hold it.
      (
        Ty::Dict {
          entries: Some(entries),
          ..
        },
        index,
      ) if self.running_later > 0
        && look_up(entries, index, &|key: &Ty| self.dict_key(key)) == Some(Found::Absent) =>
      {
        Ty::External
      }
      (
        Ty::Dict {
          entries: Some(entries),
          ..
        },
        index,
      ) if matches!(object, Ty::Ref(dict) if !self.scope.heap.is_summary(*dict))
        && !self.scope.heap.is_declared(object)
        && look_up(entries, index, &|key: &Ty| self.dict_key(key)) == Some(Found::Absent) =>
      {
        self.error(
          Rule::MissingKey,
          format!(
            "`{}` is not a key of `{}`",
            self.show(index),
            self.show(object)
          ),
          span,
        );
        Ty::Error
      }
      (Ty::Dict { value, .. }, _) => value.read_element(),
      // A character of a string written out; past its end, `IndexError`.
      (Ty::Str(Some(text)), Ty::Int(Some(index))) if !self.scope.heap.is_declared(object) => {
        let chars: Vec<char> = text.chars().collect();
        let len = chars.len() as i64;
        let position = if *index < 0 { len + index } else { *index };
        match usize::try_from(position).ok().and_then(|i| chars.get(i)) {
          Some(c) => Ty::Str(Some(c.to_string().into())),
          None => {
            self.error(
              Rule::IndexOutOfRange,
              format!("index {index} is out of range for `{}`", self.show(object)),
              span,
            );
            Ty::Error
          }
        }
      }
      (Ty::Str(_) | Ty::StrAround(_), Ty::Int(_)) => Ty::Str(None),
      // An object that is a dict: what the dict it holds has under the key.
      (Ty::Instance { .. }, _) if let Some(held) = self.held_dict_for(object, "__getitem__") => {
        self.infer_subscript(&held, index, span)
      }
      (Ty::Instance { .. }, _) => {
        match self.call_dunder(object, "__getitem__", vec![index.clone()]) {
          Some(item) => item,
          // Something it inherits from outside answers, and may call on any of its methods
          // (`__missing__`, for a dict).
          None => {
            self.used_unseen(object);
            self.escape(index);
            Ty::External
          }
        }
      }
      // By an index not known to be a number (6.3.3): one of the items, or, where the index is a
      // slice, a sequence of them. Which is not known, but what is done to it is done to them.
      (Ty::List(item, _) | Ty::TupleOf(item), _) => item_or_slice(item),
      (Ty::Tuple(items), _) => item_or_slice(&Ty::union(items.iter().cloned())),
      // One of several, an object of the project among them, whose `__getitem__` is not taken to
      // have run: what a sequence among them would give.
      (Ty::Union(members), _) => {
        let items = members.iter().filter_map(|member| match self.load(member) {
          Ty::List(item, _) | Ty::TupleOf(item) => Some(item_or_slice(&item)),
          Ty::Tuple(items) => Some(item_or_slice(&Ty::union(items))),
          _ => None,
        });
        let given = Ty::union(items.chain([Ty::External]).collect::<Vec<_>>());
        self.forget_held(object);
        given
      }
      // TODO: item constraints on parameters.
      _ => {
        // The item may be something the object holds, read out as nothing in particular.
        self.forget_held(object);
        Ty::External
      }
    }
  }

  /// The bounds of a slice, evaluated, in order; `None` for one left out, which is what the
  /// `slice` made of them holds (6.3.3).
  fn slice_bounds(&mut self, bounds: [Option<ExprId>; 3]) -> [Ty; 3] {
    bounds.map(|bound| bound.map_or(Ty::None, |bound| self.infer_expr(bound)))
  }

  /// Each of `bounds` as a number, or `None` for `None`, when all are known.
  fn bound_numbers(&self, bounds: &[Ty; 3]) -> Option<[Option<i64>; 3]> {
    let mut numbers = [None; 3];
    for (number, bound) in numbers.iter_mut().zip(bounds) {
      *number = match self.load(bound) {
        Ty::None => None,
        Ty::Int(Some(value)) => Some(value),
        Ty::Bool(Some(value)) => Some(i64::from(value)),
        _ => return None,
      };
    }
    Some(numbers)
  }

  /// A bound that is not a number is asked for one (`__index__`).
  fn ask_bounds(&mut self, bounds: &[Ty; 3]) {
    for bound in bounds {
      if !matches!(self.load(bound), Ty::Int(_) | Ty::Bool(_) | Ty::None) {
        self.used_through(bound, &["__index__"]);
      }
    }
  }

  /// The `slice` object with these bounds, which it holds as they are and never changes: what
  /// its stub's type variables stand for. A bound that is an object is not followed in it, and
  /// may be read from it unseen.
  pub(super) fn slice_object(&mut self, bounds: &[Ty; 3]) -> Ty {
    let held = bounds
      .iter()
      .map(|bound| {
        if bound.reaches_state() {
          self.escape(bound);
          return Ty::External;
        }
        bound.clone()
      })
      .collect();
    match self.stub_object("builtins", "slice") {
      Ty::StubInstance(stub, _) => Ty::StubInstance(stub, held),
      other => other,
    }
  }

  /// `start:stop:step` making a `slice` (see [`hir::Expr::SliceObject`]).
  pub(super) fn infer_slice_object(&mut self, bounds: [Option<ExprId>; 3]) -> Ty {
    let bounds = self.slice_bounds(bounds);
    self.ask_bounds(&bounds);
    self.slice_object(&bounds)
  }

  /// Whether `target` is a slice written out of what is a list now.
  pub(super) fn is_slice_of_list(&self, target: &hir::AssignTarget) -> bool {
    let hir::AssignTarget::Subscript { object, index } = target else {
      return false;
    };
    matches!(self.module.exprs[*index], Expr::SliceObject { .. })
      && self.peek_value(*object).is_some_and(|object| matches!(self.scope.heap.load(&object), Ty::List(..)))
  }

  /// `ty`, what `value` gives, as it is put in a slice of a list, which goes through it (Library
  /// Reference, "Mutable Sequence Types"): itself where its items are known one by one, or else a
  /// tuple of what it gives.
  pub(super) fn put_in_slice(&mut self, value: ExprId, ty: Ty) -> Ty {
    if let Ty::Str(Some(text)) = &ty {
      return Ty::Tuple(text.chars().map(|one| Ty::Str(Some(one.to_string().into()))).collect());
    }
    if self.scope.heap.is_declared(&ty)
      || *ty.undeclared().0 == Ty::External
      || self.items_unpacked(&ty).is_some()
      || self.cannot_go_through(value, &ty)
    {
      return ty;
    }
    match self.consume_counted(value, ty) {
      (Some(element), _) => Ty::TupleOf(Box::new(element)),
      (None, _) => Ty::Tuple(Vec::new()),
    }
  }

  /// `object[index] = value`, `index` a slice of a list: a step of zero raises, and so does another
  /// step than one where what the value holds is not as many as it picks.
  pub(super) fn check_slice_filled(&mut self, object: &Ty, index: &Ty, value: &Ty, at: TextRange) {
    let Some(numbers) = self.bounds_held(index).and_then(|bounds| self.bound_numbers(&bounds)) else {
      return;
    };
    let Ty::List(_, items) = self.load(object) else {
      return;
    };
    let message = if numbers[2] == Some(0) {
      "slice step cannot be zero".to_string()
    } else if !matches!(numbers[2], None | Some(1))
      && let Some(picked) = items.and_then(|items| slice_positions(items.len(), numbers))
      && let Some(given) = self.items_unpacked(value)
      && given.len() != picked.len()
    {
      format!(
        "{} item(s) are assigned to a slice of {}, which takes as many as it picks where it has a step",
        given.len(),
        picked.len()
      )
    } else {
      return;
    };
    self.error(Rule::BadValue, message, at);
  }

  /// The bounds of `index`, where it is a slice made by code followed.
  pub(super) fn bounds_held(&self, index: &Ty) -> Option<[Ty; 3]> {
    match index {
      Ty::StubInstance(stub, held) if &*stub.name == SLICE => held.clone().try_into().ok(),
      _ => None,
    }
  }

  /// `slice.indices(length)`: the start, stop and step that pick, from a sequence that long,
  /// what the slice does.
  pub(super) fn slice_indices(&self, bounds: &[Ty; 3], length: &Ty) -> Option<Ty> {
    let numbers = self.bound_numbers(bounds)?;
    let Ty::Int(Some(length)) = length else {
      return None;
    };
    let (start, stop, step) = slice_range(usize::try_from(*length).ok()?, numbers)?;
    Some(Ty::Tuple([start, stop, step].map(|number| Ty::Int(Some(number))).to_vec()))
  }

  /// An object of class `name` of module `module` of the standard library, as its stub
  /// describes it.
  pub(super) fn stub_object(&self, module: &str, name: &str) -> Ty {
    match self.stdlib.class_named(module, name) {
      Some(class) => match self.stdlib.value(class) {
        Ty::Stub(stub) => Ty::StubInstance(stub, Vec::new()),
        _ => Ty::External,
      },
      None => Ty::External,
    }
  }

  /// `del object[start:stop:step]`: a list loses the items between the bounds, where they and
  /// the bounds are known, and otherwise which items it has is not known; an object of the
  /// project is asked with its `__delitem__`, handed a `slice`. A step of zero raises.
  pub(super) fn delete_slice(
    &mut self,
    id: ExprId,
    object: ExprId,
    object_ty: &Ty,
    bounds: [Option<ExprId>; 3],
  ) {
    let bounds = self.slice_bounds(bounds);
    let numbers = self.bound_numbers(&bounds);
    let held = self.load(object_ty);
    if matches!(held, Ty::List(..)) && numbers.as_ref().is_some_and(|numbers| numbers[2] == Some(0)) {
      self.error(
        Rule::BadValue,
        "slice step cannot be zero".to_string(),
        self.module.span(id),
      );
      return;
    }
    self.ask_bounds(&bounds);
    match held {
      Ty::List(element, items) => {
        let left = items.as_ref().and_then(|items| {
          let numbers = numbers.as_ref()?;
          let removed = slice_positions(items.len(), *numbers)?;
          Some(
            items
              .iter()
              .enumerate()
              .filter(|(at, _)| !removed.contains(at))
              .map(|(_, item)| item.clone())
              .collect::<Vec<_>>(),
          )
        });
        self.store_collection(Some(object), object_ty, Ty::List(element, left.map(Shared::new)));
      }
      Ty::Instance { .. } => {
        let slice = self.slice_object(&bounds);
        if self.call_dunder(object_ty, "__delitem__", vec![slice]).is_none() {
          self.used_unseen(object_ty);
        }
      }
      // Not one that can lose items: `require_dunder` has said so.
      Ty::Tuple(_) | Ty::TupleOf(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::Range(_) => {}
      _ => {
        self.used_unseen(object_ty);
        for bound in &bounds {
          self.escape(bound);
        }
      }
    }
  }

  /// `object[start:stop:step]`, read.
  pub(super) fn infer_slice(&mut self, id: ExprId, object: ExprId, bounds: [Option<ExprId>; 3]) -> Ty {
    let object_ty = self.infer_expr(object);
    let bounds = self.slice_bounds(bounds);
    self.sliced(&object_ty, &bounds, self.module.span(id))
  }

  /// What `object` gives for a `slice` with these bounds. A list, tuple, string, `bytes` or
  /// `range` gives a new one of the same kind, holding what is between the bounds; known item by
  /// item where the items and the bounds are (each bound an integer or `None`). An object of the
  /// project is asked with its `__getitem__`, handed the `slice`.
  fn sliced(&mut self, object_ty: &Ty, bounds: &[Ty; 3], span: TextRange) -> Ty {
    // `object[a:b]` is `object[slice(a, b)]` (6.3.3); on Python 2, `__getslice__` may answer it.
    if !self.on_python2() && self.has_item_method(object_ty, "__getitem__") == Some(false) {
      let message = format!("`{}` is not subscriptable", self.show(object_ty));
      self.error(Rule::NotSubscriptable, message, span);
      return Ty::Error;
    }
    let numbers = self.bound_numbers(bounds);
    let held = self.load(object_ty);
    let sequence = matches!(
      held,
      Ty::List(..) | Ty::Tuple(_) | Ty::TupleOf(_) | Ty::Str(_) | Ty::StrAround(_) | Ty::Range(_)
    ) || self.is_stub_instance_of(&held, "builtins.bytes");
    if sequence && numbers.is_some_and(|numbers| numbers[2] == Some(0)) {
      self.error(
        Rule::BadValue,
        "slice step cannot be zero".to_string(),
        span,
      );
      return Ty::Error;
    }
    self.ask_bounds(bounds);
    let between = |len: usize| slice_positions(len, numbers?);
    match held {
      Ty::List(element, items) => {
        let picked = items.as_ref().and_then(|items| {
          between(items.len()).map(|at| at.iter().map(|i| items[*i].clone()).collect::<Vec<_>>())
        });
        let list = match picked {
          Some(picked) => Ty::list_of(picked),
          None => Ty::List(element, None),
        };
        self.alloc(list)
      }
      Ty::Tuple(items) => match between(items.len()) {
        Some(at) => Ty::Tuple(at.iter().map(|i| items[*i].clone()).collect()),
        // Of a length not known.
        None if items.is_empty() => Ty::Tuple(items),
        None => Ty::TupleOf(Box::new(Ty::union(items))),
      },
      // Some of its items, as many as there are.
      Ty::TupleOf(item) => Ty::TupleOf(item),
      Ty::Str(Some(text)) => {
        let chars: Vec<char> = text.chars().collect();
        match between(chars.len()) {
          Some(at) => Ty::Str(Some(
            at.iter().map(|i| chars[*i]).collect::<String>().into(),
          )),
          None => Ty::Str(None),
        }
      }
      Ty::Str(None) | Ty::StrAround(_) => Ty::Str(None),
      Ty::Range(values) => match between(values.len()) {
        Some(at) => Ty::Range(at.iter().map(|i| values[*i]).collect()),
        None => Ty::Iterable(Box::new(Ty::Int(None))),
      },
      ref bytes if self.is_stub_instance_of(bytes, "builtins.bytes") => bytes.clone(),
      Ty::Instance { .. } => {
        let slice = self.slice_object(bounds);
        match self.call_dunder(object_ty, "__getitem__", vec![slice]) {
          Some(item) => item,
          None => {
            self.used_unseen(object_ty);
            Ty::External
          }
        }
      }
      _ => {
        // What it is is not known: it may run any of its methods, and give anything it holds.
        self.used_unseen(object_ty);
        for bound in bounds {
          self.escape(bound);
        }
        Ty::External
      }
    }
  }

  /// Whether `held` is an object of the stub class `name` (`builtins.bytes`).
  fn is_stub_instance_of(&self, held: &Ty, name: &str) -> bool {
    matches!(held, Ty::StubInstance(stub, _) if &*stub.name == name)
  }

  /// Records that the collection `collection`, reached through `place`, now holds `after`.
  /// Every name for the same object sees the change. A collection that only may be the same
  /// object may or may not have changed, so its contents are forgotten.
  /// `list.insert(i, item)` on `list`, at an index not known: the list holds `item` too,
  /// where among its items is not known.
  pub(in crate::infer) fn insert_into_list(&mut self, list: &Ty, at: Option<usize>, item: &Ty) {
    if let Ty::List(elem, items) = self.load(list) {
      let items = items.zip(at).map(|(mut items, at)| {
        items.insert(at, item.clone());
        items
      });
      let items = items.filter(|items| Ty::trackable(items));
      self.store_collection(None, list, Ty::List(added(&elem, item), items));
    }
  }

  pub(super) fn store_collection(&mut self, place: Option<ExprId>, collection: &Ty, after: Ty) {
    let Ty::Ref(target) = collection else {
      return;
    };
    let target = *target;
    let mut after = after;
    self.scope.heap.compact(&mut after);
    let before = self.scope.heap.contents(target);
    let exact = !self.scope.heap.is_summary(target);
    if exact {
      self.scope.heap.store(target, after.clone());
    }
    // Whatever else may be it (see `Heap::may_be_one`).
    for other in self.scope.heap.may_be(target) {
      if exact && other.id == target.id {
        continue;
      }
      if self.scope.heap.contents(other) != after {
        self.scope.heap.may_have_become(other, &after);
      }
    }

    // What is put in one that is shown without what it holds is not seen in it later.
    if self.scope.heap.hides_values(target) {
      self.forget_held(&after);
    }

    // Objects it held that it no longer names may still be in it. One folded into an object
    // that stands for any of its kind is still named.
    let mut gone = Vec::new();
    before.held_objects(&mut gone);
    let mut kept = Vec::new();
    after.held_objects(&mut kept);
    for object in gone {
      if !kept.iter().any(|kept| self.scope.heap.still_names(*kept, object)) {
        self.forget_held(&Ty::Ref(object));
      }
    }

    if exact {
      return;
    }
    // A method changes the object the place holds (`self.items.remove(x)` rebinds nothing). One
    // taken on trust from a declaration holds what that says, changed or not: the place keeps
    // it, and a loop that changes it each pass settles on it.
    if self.scope.heap.is_declared(collection) {
      return;
    }
    // The place it was reached through certainly holds it, whichever object it is: it gets
    // an object of its own that has the change.
    let Some(place) = place else {
      return;
    };
    let own = self.scope.heap.alloc_standing_for(target, after);
    if let (Ty::Ref(own), Some(kind)) = (&own, self.dict_kind(target)) {
      self.dict_kinds.insert(own.id, kind);
    }
    match &self.module.exprs[place] {
      Expr::Name(name) => self.scope.narrow(name, own),
      Expr::Attribute { object, attr } => {
        // `object` has been inferred once already, as part of `place`.
        self.quietly(|this| this.assign_attribute(*object, attr, own));
      }
      _ => {}
    }
  }

  /// `target op= operand`, lowered as `target = target op operand` in `value`, when the target
  /// holds an object that `op=` changes in place rather than replaces: every other holder of the
  /// object sees the change, which rebinding would lose. Returns `false`, having done nothing,
  /// when it is an ordinary rebinding.
  pub(super) fn assign_in_place(&mut self, target: &'m hir::AssignTarget, value: ExprId) -> bool {
    let Expr::Binary { op, lhs, rhs } = &self.module.exprs[value] else {
      return false;
    };
    let (op, lhs, rhs) = (*op, *lhs, *rhs);
    // A look at what the target holds; the ordinary path reports anything wrong with it.
    let held = self.quietly(|this| this.infer_expr(lhs));
    match &self.load(&held) {
      Ty::List(elements, items) => {
        let operand = self.infer_expr(rhs);
        let more = self.items_of(&operand);
        let (elements, items) = match (op, &operand) {
          (hir::BinaryOp::Add, _) => (
            added(elements, &self.elements_of(&operand)),
            items.as_ref().zip(more).map(|(items, more)| {
              let mut items = items.clone();
              items.extend(more);
              items
            }),
          ),
          // Repeated no times, it is empty.
          (hir::BinaryOp::Mul, Ty::Int(Some(count))) if *count <= 0 => {
            (Box::new(Ty::Never), Some(Shared::default()))
          }
          _ => (elements.clone(), None),
        };
        let items = items.filter(|items| Ty::trackable(items));
        self.store_collection(Some(lhs), &held, Ty::List(elements, items));
        self.put_back(target, held);
        true
      }
      // A set changes in place (`set.__ior__` and the like): what `|=` and `^=` add, it may
      // hold; `&=` and `-=` only take away. A frozen one has none of those: the name is bound to a
      // new one (7.2.1).
      Ty::Set(SetKind::Set, elements, _)
        if matches!(
          op,
          hir::BinaryOp::BitOr | hir::BinaryOp::BitAnd | hir::BinaryOp::BitXor | hir::BinaryOp::Sub
        ) =>
      {
        let operand = self.infer_expr(rhs);
        let contents = self.load(&held);
        if let Some(after) = self.set_changed_by(op, &contents, &operand) {
          self.store_collection(Some(lhs), &held, after);
          self.put_back(target, held);
          return true;
        }
        let more = self.elements_of(&operand);
        let elements = match op {
          hir::BinaryOp::BitOr => added(elements, &more),
          hir::BinaryOp::BitXor => added(&removed(elements), &more),
          _ => removed(elements),
        };
        self.store_collection(Some(lhs), &held, Ty::Set(SetKind::Set, elements, None));
        self.put_back(target, held);
        true
      }
      // A dict too, with `|=`: as `update` (3.9).
      Ty::Dict { .. } if op == hir::BinaryOp::BitOr => {
        let operand = self.infer_expr(rhs);
        if self
          .infer_collection_method(lhs, &held, "update", std::slice::from_ref(&operand))
          .is_none()
        {
          self.escape_expr(lhs, &held);
        }
        self.put_back(target, held);
        true
      }
      // An object whose class is the project's: its in-place method (`__iadd__`, `__ior__`,
      // ...) where it has one, and what that gives is bound to the target; else the binary
      // operator, as `target op value` (3.3.8).
      Ty::Instance { .. } if self.class_of(&held).is_some_and(|class| !self.is_opaque(class)) => {
        let operand = self.infer_expr(rhs);
        let (method, _) = super::ops::binary_methods(op);
        let in_place = format!("__i{}", &method[2..]);
        let class = self.class_of(&held).expect("checked by the guard");
        let result = match self.class_attribute(class, &in_place) {
          Some(_) => self
            .call_dunder(&held, &in_place, vec![operand])
            .unwrap_or(Ty::External),
          None => match self.binary_dunder(op, &held, &operand) {
            Some(result) => result,
            None => self.infer_binary(op, &held, &operand, self.module.span(value)),
          },
        };
        self.assign(target, result);
        true
      }
      // `__iadd__` and the like may do anything to the object.
      Ty::Instance { .. } => {
        self.infer_expr(rhs);
        self.escape_expr(lhs, &held);
        self.assign(target, Ty::External);
        true
      }
      _ => false,
    }
  }

  /// What `target op= operand` leaves is assigned to the target (7.2.1), changed in place or not.
  /// Where that is an item of a list or dict, the object it has there already is put there again; a
  /// slice of a list is a new one, and anything else is asked with its `__setitem__`.
  fn put_back(&mut self, target: &'m hir::AssignTarget, held: Ty) {
    let hir::AssignTarget::Subscript { object, index } = target else {
      return;
    };
    let sliced = matches!(self.module.exprs[*index], Expr::SliceObject { .. });
    let of = self.quietly(|this| this.infer_expr(*object));
    if sliced || !matches!(self.load(&of), Ty::List(..) | Ty::Dict { .. }) {
      self.assign(target, held);
    }
  }

  /// A `defaultdict`, `target`, keeps `made` under `index`, as reading a key it does not hold
  /// does. One that stands for several is forgotten instead: which of them it was is not known.
  fn keep_default(&mut self, target: crate::ty::ObjectRef, index: &Ty, made: &Ty) {
    if self.scope.heap.is_summary(target) {
      self.scope.heap.forget(target);
      return;
    }
    let Ty::Dict {
      key,
      value: old,
      entries,
      known,
    } = self.scope.heap.contents(target)
    else {
      return;
    };
    self.hashed(index);
    let (entries, known) = put_in(entries.as_deref(), known.as_deref(), index, made, &|key: &Ty| self.dict_key(key));
    let values = match &entries {
      Some(entries) => Box::new(Ty::union(entries.values().map(|entry| entry.value.clone()))),
      None => Box::new(Ty::union([*old, made.clone()])),
    };
    let after = Ty::Dict {
      key: added(&key, index),
      value: values,
      entries,
      known,
    };
    self.scope.heap.store(target, after);
  }

  /// `object[index] = value`, where `object` has type `object_ty`.
  pub(super) fn assign_item(&mut self, object: ExprId, object_ty: &Ty, index: Ty, value: Ty) {
    self.assign_item_at(Some(object), object_ty, index, value);
  }

  /// What `method` of the collection `ty` raises for finding nothing to take out, or not what `args`
  /// say to find: an item at an index past the end (`IndexError`), a value a sequence does not hold
  /// (`ValueError`), or a key or member that is not there (`KeyError`). `None` where it may be there.
  /// Assigning and deleting an item are `__setitem__` and `__delitem__`.
  pub(super) fn finds_nothing(&mut self, ty: &Ty, method: &str, args: &[Ty]) -> Option<(Rule, String)> {
    if !matches!(
      method,
      "pop" | "popitem" | "remove" | "index" | "__setitem__" | "__delitem__"
    ) || !self.held_exactly(ty)
    {
      return None;
    }
    let held = self.load(ty);
    let past_the_end = |len: usize, at: i64| position(len, at).is_none();
    let key_of = |key: &Ty| self.dict_key(key);
    match (&held, method, args) {
      (Ty::List(_, Some(items)), "pop", []) if items.is_empty() => {
        Some((Rule::IndexOutOfRange, "`pop` from an empty list".to_string()))
      }
      (Ty::List(_, Some(items)), "pop" | "__delitem__", [Ty::Int(Some(at))])
      | (Ty::List(_, Some(items)), "__setitem__", [Ty::Int(Some(at)), ..])
        if past_the_end(items.len(), *at) =>
      {
        let message = format!("index {at} is out of range for `{}`", self.show(ty));
        Some((Rule::IndexOutOfRange, message))
      }
      (Ty::List(_, Some(items)) , "remove" | "index", [item]) => {
        let items = items.to_vec();
        self.holds_none_equal(ty, &items, item)
      }
      (Ty::Tuple(items), "index", [item]) => self.holds_none_equal(ty, items, item),
      (Ty::Set(_, _, Some(members)), "pop", []) if members.is_empty() => {
        Some((Rule::MissingKey, "`pop` from an empty set".to_string()))
      }
      (Ty::Dict { entries: Some(entries), .. }, "popitem", _) if entries.is_empty() => {
        Some((Rule::MissingKey, "`popitem` from an empty dict".to_string()))
      }
      (Ty::Set(_, _, Some(entries)), "remove", [key])
      | (Ty::Dict { entries: Some(entries), .. }, "pop" | "__delitem__", [key])
        if look_up(entries, key, &key_of) == Some(Found::Absent) =>
      {
        let what = if matches!(held, Ty::Set(..)) { "in" } else { "a key of" };
        Some((Rule::MissingKey, format!("`{}` is not {what} `{}`", self.show(key), self.show(ty))))
      }
      _ => None,
    }
  }

  /// What finding `item` among `items`, all that the sequence `ty` holds, raises where none is equal
  /// to it.
  fn holds_none_equal(&mut self, ty: &Ty, items: &[Ty], item: &Ty) -> Option<(Rule, String)> {
    for held in items {
      if self.matches_member(item, held) != Some(false) {
        return None;
      }
    }
    Some((Rule::BadValue, format!("`{}` is not in `{}`", self.show(item), self.show(ty))))
  }

  /// Whether what `ty` holds is all it holds when this runs: not one object that stands for several,
  /// nor one taken on trust, nor one that code run later finds, which may hold others by then.
  fn held_exactly(&self, ty: &Ty) -> bool {
    !matches!(ty, Ty::Ref(_))
      || self.running_later == 0 && !self.stands_for_several(ty) && !self.scope.heap.is_declared(ty)
  }

  /// Reports, at `at`, that `method` finds nothing to take out of `ty` (see [`Self::finds_nothing`]):
  /// of one of several, where it does in none of them.
  pub(super) fn takes_what_is_not_there(&mut self, ty: &Ty, method: &str, args: &[Ty], at: TextRange) -> bool {
    let found = match ty {
      Ty::Union(members) => {
        let mut first = None;
        for member in members {
          let Some(found) = self.finds_nothing(member, method, args) else {
            return false;
          };
          first.get_or_insert(found);
        }
        first
      }
      one => self.finds_nothing(one, method, args),
    };
    let Some((rule, message)) = found else {
      return false;
    };
    self.error(rule, message, at);
    true
  }

  /// The types of `count` names unpacked from `ty`. Where it is one of several, each name is
  /// what any of them gives it; `None`, or one that does not hold as many, raises.
  pub(super) fn unpacked_to(&self, ty: &Ty, count: usize) -> Vec<Ty> {
    let Ty::Union(members) = ty else {
      return self.load(ty).unpack(count);
    };
    let mut names: Option<Vec<Ty>> = None;
    for member in members.iter().filter(|member| **member != Ty::None) {
      let held = self.load(member);
      if held.unpacked_len().is_some_and(|len| len != count) {
        continue;
      }
      let given = held.unpack(count);
      names = Some(match names {
        Some(names) => names.iter().zip(&given).map(|(a, b)| a.join(b)).collect(),
        None => given,
      });
    }
    names.unwrap_or_else(|| vec![Ty::External; count])
  }

  /// The types of `count` names unpacked from `ty`, the one at `starred` taking what is left over as
  /// a new list (7.2).
  pub(super) fn unpacked_around(&mut self, ty: &Ty, count: usize, starred: usize) -> Vec<Ty> {
    let after = count - starred - 1;
    match self.items_unpacked(ty) {
      Some(mut items) if items.len() + 1 >= count => {
        let last = items.split_off(items.len() - after);
        let rest = items.split_off(starred);
        items.push(self.alloc(Ty::list_of(rest)));
        items.extend(last);
        items
      }
      _ => {
        let element = self.elements_of(ty);
        let mut names = vec![element.clone(); count];
        names[starred] = self.alloc(Ty::List(Box::new(element), None));
        names
      }
    }
  }

  /// Whether unpacking `ty` into `named` targets raises `ValueError`, for not giving as many items,
  /// or, with a starred target besides, for giving fewer: reported, at `at`. One of several does if
  /// each of them would.
  pub(super) fn unpacks_wrong_number(&mut self, ty: &Ty, named: usize, starred: bool, at: TextRange) -> bool {
    // What is found to fit says nothing of what was taken on trust.
    let relied = self.relied.on_declared.get();
    let members = match ty {
      Ty::Union(members) => &members[..],
      one => std::slice::from_ref(one),
    };
    let mut found = None;
    for member in members {
      let wrong = match self.items_given(member) {
        Some((_, most)) if most < named => format!("not enough values to unpack (expected {named}, got {most})"),
        Some((least, _)) if least > named && !starred => {
          format!("too many values to unpack (expected {named}, got {least})")
        }
        _ => {
          self.relied.on_declared.set(relied);
          return false;
        }
      };
      found.get_or_insert(wrong);
    }
    let Some(mut message) = found else {
      return false;
    };
    if starred {
      message = message.replace("expected ", "expected at least ");
    }
    self.error(Rule::BadValue, message, at);
    true
  }

  /// How many items going through `ty` gives, at least and at most, where that is known.
  pub(super) fn items_given(&self, ty: &Ty) -> Option<(usize, usize)> {
    // The keys, values or items of a dict are as many as it holds.
    if let Ty::View(dict, part) = ty {
      return part.of_dict().then(|| self.items_given(dict)).flatten();
    }
    if !self.held_exactly(ty) {
      return None;
    }
    let held = self.load(ty);
    let exactly = match &held {
      Ty::Tuple(items) => items.len(),
      Ty::List(_, Some(items)) => items.len(),
      Ty::Range(numbers) => numbers.len(),
      // Python 2 counts the bytes of one not marked `u`.
      Ty::Str(Some(text)) if text.is_ascii() || !self.on_python2() => text.chars().count(),
      Ty::Set(..) | Ty::Dict { .. } => {
        let entries = held.members().or_else(|| held.entries())?;
        // One that may be the same as another may not be one of its own.
        let certain = entries
          .iter()
          .filter(|(name, entry)| entry.present && !entries.keys().any(|other| name.may_equal(other)))
          .count();
        return Some((certain, entries.len()));
      }
      _ => return None,
    };
    Some((exactly, exactly))
  }

  /// Does `work` on each of `members`, a value that is one of them, from the same state, and
  /// joins what each leaves, as for a call of one of several (see `call.rs`): what only some
  /// of them find is not reported.
  pub(super) fn on_each_member(&mut self, members: &[Ty], mut work: impl FnMut(&mut Self, &Ty)) {
    let before = self.scope.clone();
    let mut states = Vec::new();
    let mut found_by_each = Vec::new();
    for member in members {
      match self.budget.fuel.checked_sub(super::call::UNION_CALLEE_COST) {
        Some(left) => self.budget.fuel = left,
        None => self.budget.exhausted = true,
      }
      self.scope = before.clone();
      let marks = self.findings_mark();
      self.as_one_of_several(|this| work(this, member));
      found_by_each.push(self.take_findings(&marks));
      states.push(std::mem::replace(&mut self.scope, before.clone()));
    }
    let mut states = states.into_iter();
    if let Some(first) = states.next() {
      self.scope = first;
    }
    for state in states {
      self.scope.merge_as(state, Cause::Ordinary(self.depth()));
    }
    self.scope.leave_conditions(self.depth());
    self.keep_common_findings(found_by_each);
  }

  /// `object[index] = value`, for an object no expression names (a function's `__dict__`).
  pub(super) fn assign_item_into(&mut self, object_ty: &Ty, index: Ty, value: Ty) {
    self.assign_item_at(None, object_ty, index, value);
  }

  /// `target.update(other)`, two dicts in the store no expression names: what `other` holds
  /// put in `target`, as `dict.update` does.
  pub(super) fn update_dict_with(&mut self, target: &Ty, other: &Ty) {
    let (Ty::Ref(object), Some(from)) = (target, self.scope.heap.contents_of(other)) else {
      return;
    };
    let into = self.scope.heap.contents(*object);
    let Ty::Dict {
      key, value, entries, ..
    } = &into
    else {
      return;
    };
    let Ty::Dict {
      key: other_key,
      value: other_value,
      entries: other_entries,
      ..
    } = &from
    else {
      self.forget_held(target);
      return;
    };
    let entries = updated_entries(entries.as_deref(), other_entries.as_deref());
    let known = match entries {
      Some(_) => None,
      None => updated_known(&into, &from),
    };
    let updated = Ty::Dict {
      key: Box::new(key.join(other_key)),
      value: Box::new(value.join(other_value)),
      entries,
      known,
    };
    self.store_collection(None, target, updated);
  }

  /// `del object[index]`, for an object no expression names.
  pub(super) fn delete_item_from(&mut self, object_ty: &Ty, index: Ty) {
    self.delete_item_at(None, object_ty, index);
  }

  /// [`TyCheck::assign_item`], reached through `object` if anything names it.
  fn assign_item_at(&mut self, object: Option<ExprId>, object_ty: &Ty, index: Ty, value: Ty) {
    if let Ty::Union(members) = object_ty {
      // Into `None` it raises: where the path goes on, it is one of the others.
      if members.contains(&Ty::None) {
        let rest = Ty::union(members.iter().filter(|member| **member != Ty::None).cloned());
        return self.assign_item_at(object, &rest, index, value);
      }
      // One of a few: put into each, from the same state, as if it were the one; what each
      // leaves is joined.
      if members.len() <= super::call::MAX_UNION_CALLEES {
        let members = members.clone();
        return self.on_each_member(&members, |this, member| {
          this.assign_item_at(None, member, index.clone(), value.clone());
        });
      }
      // Any of several objects may be the one changed: what each holds is no longer known,
      // and what was put in may be in any of them.
      self.forget_members(members);
      self.forget_held(&value);
      self.forget_held(&index);
      return;
    }
    // `globals()["name"] = value` binds the module's name.
    if let Ty::Namespace(name) = object_ty {
      return self.namespace_put(name, &index, value);
    }
    let updated = match &self.load(object_ty) {
      // An object nothing is known about loads as `Unknown`, below.
      Ty::Instance { .. } => {
        // An object that is a dict: put in the dict it holds.
        if let Some(held) = self.held_dict_for(object_ty, "__setitem__") {
          return self.assign_item_at(None, &held, index, value);
        }
        self.call_dunder(object_ty, "__setitem__", vec![index, value]);
        return;
      }
      // Put into something we do not follow: what is done to it through there is not seen.
      Ty::External | Ty::Error => {
        if let Ty::Ref(target) = object_ty {
          crate::heap::note_wrote_unknown(target.id);
        }
        self.forget_held(&value);
        self.forget_held(&index);
        return;
      }
      // Assigning to a slice of a list puts what the value holds where those items were (7.2).
      Ty::List(elem, items) if self.is_stub_instance_of(&self.load(&index), SLICE) => {
        let put = self.elements_of(&value);
        let numbers = self
          .bounds_held(&index)
          .and_then(|bounds| self.bound_numbers(&bounds));
        let given = self.items_unpacked(&value);
        let items = items.as_ref().zip(numbers).zip(given).and_then(|((items, numbers), given)| {
          let mut items = items.to_vec();
          if matches!(numbers[2], None | Some(1)) {
            let (start, stop, _) = slice_range(items.len(), numbers)?;
            let (start, stop) = (usize::try_from(start).ok()?, usize::try_from(stop.max(start)).ok()?);
            items.splice(start..stop, given);
          } else {
            // Each in the place of one it picks, as many as those are.
            let picked = slice_positions(items.len(), numbers)?;
            if picked.len() != given.len() {
              return None;
            }
            for (at, item) in picked.into_iter().zip(given) {
              items[at] = item;
            }
          }
          Ty::trackable(&items).then_some(items)
        });
        let updated = match items {
          Some(items) => Ty::list_of(items),
          // All there was, replaced.
          None if matches!(numbers, Some([None | Some(0), None, None | Some(1)])) => Ty::List(Box::new(put.clone()), None),
          None => Ty::List(replaced(elem, &put), None),
        };
        // What the value holds is in there now, and not the value.
        self.forget_unless_named(&put, &updated);
        self.store_collection(object, object_ty, updated);
        return;
      }
      // Assigning to a list index replaces an element.
      Ty::List(elem, items) => {
        // An item replaced where it is known which.
        let items = match (items, &index) {
          (Some(items), Ty::Int(Some(at))) => position(items.len(), *at).map(|at| {
            let mut items = items.clone();
            items[at] = value.clone();
            items
          }),
          _ => None,
        };
        let items = items.filter(|items| Ty::trackable(items));
        // Known item by item, the list holds just those: no kind of item is left over.
        let elements = match &items {
          Some(items) => Box::new(Ty::union(items.iter().cloned())),
          // Perhaps a slice, and then what the value holds is put in, not the value.
          None if self.load(&index) == Ty::External => replaced(elem, &Ty::External),
          None => replaced(elem, &value),
        };
        Ty::List(elements, items)
      }
      // Assigning to a dict key adds an entry or replaces one's value: no key goes, and an
      // equal key already there is the one kept.
      Ty::Dict {
        key,
        value: old,
        entries,
        known,
      } => {
        self.hashed(&index);
        let (entries, known) = put_in(entries.as_deref(), known.as_deref(), &index, &value, &|key: &Ty| self.dict_key(key));
        // Known key by key, the dict holds what its entries do: no kind of value is left over.
        let values = match &entries {
          Some(entries) => Box::new(Ty::union(entries.values().map(|entry| entry.value.clone()))),
          None => replaced(old, &value),
        };
        Ty::Dict {
          key: added(key, &index),
          value: values,
          entries,
          known,
        }
      }
      _ => return,
    };
    // If its new type does not name what was just put in, that is still in there.
    self.forget_unless_named(&value, &updated);
    self.forget_unless_named(&index, &updated);
    self.store_collection(object, object_ty, updated);
  }

  /// `del object[index]`. What a list or dict holds is still what its type says, if less of
  /// it: only that it was changed is kept. A missing key or index raises, which is not checked.
  pub(super) fn delete_item(&mut self, object: ExprId, object_ty: &Ty, index: Ty) {
    self.delete_item_at(Some(object), object_ty, index);
  }

  /// [`TyCheck::delete_item`], reached through `object` if anything names it.
  fn delete_item_at(&mut self, object: Option<ExprId>, object_ty: &Ty, index: Ty) {
    if let Ty::Union(members) = object_ty {
      if members.contains(&Ty::None) {
        let rest = Ty::union(members.iter().filter(|member| **member != Ty::None).cloned());
        return self.delete_item_at(object, &rest, index);
      }
      if members.len() <= super::call::MAX_UNION_CALLEES {
        let members = members.clone();
        return self.on_each_member(&members, |this, member| {
          this.delete_item_at(None, member, index.clone());
        });
      }
      self.forget_members(members);
      return;
    }
    if let Ty::Namespace(name) = object_ty {
      return self.namespace_delete(name, &index);
    }
    let loaded = self.load(object_ty);
    match &loaded {
      Ty::Instance { .. } => {
        if let Some(held) = self.held_dict_for(object_ty, "__delitem__") {
          return self.delete_item_at(None, &held, index);
        }
        self.call_dunder(object_ty, "__delitem__", vec![index]);
      }
      Ty::External | Ty::Error => self.forget_held(&index),
      Ty::List(elem, items) => {
        let items = match (items, &index) {
          (Some(items), Ty::Int(Some(at))) => position(items.len(), *at).map(|at| {
            let mut items = items.clone();
            items.remove(at);
            items
          }),
          _ => None,
        };
        let after = Ty::List(elem.clone(), items);
        self.store_collection(object, object_ty, after);
      }
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        self.hashed(&index);
        let left = take_entry(entries.as_deref(), &index, &|key: &Ty| self.dict_key(key));
        let after = holding_just(left).unwrap_or_else(|left| Ty::Dict {
          key: key.clone(),
          value: value.clone(),
          entries: left,
          known: taken_from_known(known.as_deref(), &index, &|key: &Ty| self.dict_key(key)),
        });
        self.store_collection(object, object_ty, after);
      }
      _ => {}
    }
  }

  /// Forgets the objects in `value` that `holder`'s type does not name, though it holds them.
  fn forget_unless_named(&mut self, value: &Ty, holder: &Ty) {
    let mut named = Vec::new();
    holder.held_objects(&mut named);
    let mut held = Vec::new();
    value.held_objects(&mut held);
    if held
      .iter()
      .any(|object| !named.iter().any(|named| named.id == object.id))
    {
      self.forget_held(value);
    }
  }

  /// `object_ty` is changed by `method` (`__setitem__`, `__delitem__`, or a method's name) given
  /// `args`, written `arg_exprs`, at `at`. Where it is a dict, set or list a loop is going
  /// through and its size changes, certainly or perhaps, this path notes it (see
  /// `Scope::resized`). Certainly only where it is the one object, and no test of unknown outcome
  /// was passed since the loop's step began.
  pub(super) fn note_size_change(
    &mut self,
    receiver: ExprId,
    object_ty: &Ty,
    method: &str,
    args: &[Ty],
    arg_exprs: &[ExprId],
    at: TextRange,
  ) {
    if self.iterating.is_empty() {
      return;
    }
    let members: Vec<Ty> = match object_ty {
      Ty::Union(members) => members.to_vec(),
      other => vec![other.clone()],
    };
    let one = members.len() == 1;
    for member in members {
      let Ty::Ref(object) = member else {
        continue;
      };
      let Some(iterated) = self.iterating.iter().rev().find(|iterated| iterated.object == object.id).cloned() else {
        continue;
      };
      // One that stands for several (made in a loop, or taken on trust from an annotation) is
      // the same one only where it is changed under the name, or the attributes of a name
      // (`self.items`), the loop goes through it by.
      if iterated.summary
        && !(self.fn_stack.len() == iterated.fn_depth
          && iterated.name.is_some()
          && self.place_of(receiver) == iterated.name)
      {
        continue;
      }
      // The key the step is at, given by the loop's own variable.
      let by_key = self.fn_stack.len() == iterated.fn_depth
        && arg_exprs.first().is_some_and(|arg| {
          matches!(&self.module.exprs[*arg], Expr::Name(name) if iterated.key.as_ref() == Some(name))
        });
      let held = self.load(&member);
      let key_of = |ty: &Ty| self.dict_key(ty);
      let found = || args.first().and_then(|key| find(&held, key, &key_of));
      // `Some(true)`: it changes the size; `Some(false)`: it may; `None`: it does not.
      let changes = match (iterated.kind, method, args.len()) {
        (IteratedKind::Dict, "__delitem__" | "popitem" | "clear", _) | (IteratedKind::Dict, "pop", 1) => Some(true),
        (IteratedKind::Dict, "pop", 2) if by_key => Some(true),
        (IteratedKind::Dict, "pop", 2) => match found() {
          Some(Found::Present(_)) => Some(true),
          Some(Found::Absent) => None,
          _ => Some(false),
        },
        (IteratedKind::Dict, "__setitem__" | "setdefault", _) if by_key => None,
        (IteratedKind::Dict, "__setitem__" | "setdefault", _) => match found() {
          Some(Found::Present(_)) => None,
          Some(Found::Absent) => Some(true),
          _ => Some(false),
        },
        (IteratedKind::Dict, "update", _) => Some(false),
        (IteratedKind::Set, "remove" | "pop" | "clear", _) => Some(true),
        (IteratedKind::Set, "discard", _) if by_key => Some(true),
        (IteratedKind::Set, "add", _) if by_key => None,
        (
          IteratedKind::Set,
          "discard" | "add" | "update" | "difference_update" | "intersection_update" | "symmetric_difference_update",
          _,
        ) => Some(false),
        (IteratedKind::List, "remove" | "pop" | "__delitem__" | "clear" | "insert", _) => Some(true),
        _ => None,
      };
      let Some(certain) = changes else {
        continue;
      };
      let certain = certain && one && self.conditional == iterated.conditional;
      let grows = matches!(method, "__setitem__" | "setdefault" | "update" | "add" | "insert")
        || method.ends_with("_update") && method != "difference_update" && method != "intersection_update";
      let change = crate::scope::Resized {
        module: self.current,
        at,
        certain,
        grows,
      };
      self.scope.note_resized(object.id, change);
    }
  }

  /// A method call on a list, set, dict or tuple, or `None` if `receiver_ty` is not one. `receiver`
  /// is the expression the method is called on, which a mutating method updates.
  pub(super) fn infer_collection_method(
    &mut self,
    receiver: ExprId,
    receiver_ty: &Ty,
    method: &str,
    args: &[Ty],
  ) -> Option<Ty> {
    // Finding an element compares it with what is looked for; putting one in a set, or under
    // a key, hashes it.
    match method {
      "index" | "count" | "remove" | "discard" => {
        self.used_through(receiver_ty, super::COMPARING);
        for arg in args {
          self.used_through(arg, super::COMPARING);
        }
      }
      "add" | "setdefault" | "get" | "pop" => {
        if let Some(key) = args.first() {
          self.hashed(key);
        }
      }
      _ => {}
    }
    let contents = self.load(receiver_ty);
    // What cannot change is its own copy.
    if matches!(contents, Ty::Set(SetKind::Frozen, ..)) && method == "copy" && args.is_empty() {
      return Some(receiver_ty.clone());
    }
    let followed = match &contents {
      Ty::List(..) => self.list_method(&contents, method, args),
      Ty::Set(..) => self.set_method(&contents, method, args),
      Ty::Dict { .. } => self.dict_method(receiver_ty, &contents, method, args),
      Ty::Tuple(items) if method == "index" && args.len() == 1 => {
        let at = self.first_equal(items, &args[0]);
        return Some(Ty::Int(at.and_then(|at| i64::try_from(at).ok())));
      }
      Ty::Tuple(_) | Ty::TupleOf(_) if matches!(method, "index" | "count") => return Some(Ty::Int(None)),
      Ty::Tuple(items) => return Some(item_or_slice(&Ty::union(items.iter().cloned()))),
      Ty::TupleOf(item) => return Some(item_or_slice(item)),
      _ => return None,
    };
    let (result, updated) = followed.unwrap_or_else(|| self.unknown_method(&contents, args));
    if let Some(updated) = updated {
      self.store_collection(Some(receiver), receiver_ty, updated);
    }
    Some(result)
  }

  /// Where the first of `items` that is `item`, or equals it, is (Library Reference, "Common Sequence
  /// Operations"), where that is known.
  fn first_equal(&mut self, items: &[Ty], item: &Ty) -> Option<usize> {
    for (at, held) in items.iter().enumerate() {
      if self.matches_member(item, held)? {
        return Some(at);
      }
    }
    None
  }

  /// A method of a list that is followed (Library Reference, "Mutable Sequence Types"): what it gives, and
  /// what the list is then, if that changes.
  fn list_method(
    &mut self,
    contents: &Ty,
    method: &str,
    args: &[Ty],
  ) -> Option<(Ty, Option<Ty>)> {
    let mut updated = None;
    let result = match (contents, method, args) {
      (Ty::List(elem, items), "append", [item]) => {
        let items = items.as_ref().map(|items| {
          let mut items = items.clone();
          items.push(item.clone());
          items
        });
        let items = items.filter(|items| Ty::trackable(items));
        updated = Some(Ty::List(added(elem, item), items));
        Ty::None
      }
      (Ty::List(elem, items), "insert", [at, item]) => {
        // Before the item at that index, or at an end if it is past one.
        let items = match (items, at) {
          (Some(items), Ty::Int(Some(at))) => {
            let len = items.len() as i64;
            let at = if *at < 0 {
              (len + at).max(0)
            } else {
              (*at).min(len)
            };
            let mut items = items.clone();
            items.insert(usize::try_from(at).unwrap_or_default(), item.clone());
            Some(items).filter(|items| Ty::trackable(items))
          }
          _ => None,
        };
        updated = Some(Ty::List(added(elem, item), items));
        Ty::None
      }
      // Nothing to add: the list is as it was.
      (Ty::List(elem, items), "extend", [other]) if super::call::known_empty(&self.load(other)) => {
        updated = Some(Ty::List(elem.clone(), items.clone()));
        Ty::None
      }
      (Ty::List(elem, items), "extend", [other]) => {
        let more = self.items_of(other);
        let items = items.as_ref().zip(more).map(|(items, more)| {
          let mut items = items.clone();
          items.extend(more);
          items
        });
        let items = items.filter(|items| Ty::trackable(items));
        updated = Some(Ty::List(
          added(elem, &self.elements_of(other)),
          items,
        ));
        Ty::None
      }
      // The item at an index known, from a list whose items are known.
      (Ty::List(elem, Some(items)), "pop", [] | [Ty::Int(Some(_))])
        if position(
          items.len(),
          match args {
            [Ty::Int(Some(at))] => *at,
            _ => -1,
          },
        )
        .is_some() =>
      {
        let at = match args {
          [Ty::Int(Some(at))] => *at,
          _ => -1,
        };
        let at = position(items.len(), at).unwrap_or_default();
        let mut items = items.clone();
        let taken = items.remove(at);
        updated = Some(Ty::List(removed(elem), Some(items)));
        taken
      }
      (Ty::List(elem, _), "pop", _) => {
        updated = Some(Ty::List(removed(elem), None));
        elem.read_element()
      }
      (Ty::List(elem, Some(items)), "remove", [item]) if let Some(at) = self.first_equal(items, item) => {
        let mut items = items.clone();
        items.remove(at);
        updated = Some(Ty::List(removed(elem), Some(items)));
        Ty::None
      }
      (Ty::List(elem, _), "remove", [_]) => {
        updated = Some(Ty::List(removed(elem), None));
        Ty::None
      }
      (Ty::List(_, _), "clear", []) => {
        updated = Some(Ty::list_of(Vec::new()));
        Ty::None
      }
      (Ty::List(_, Some(items)), "index", [item]) => {
        Ty::Int(self.first_equal(items, item).and_then(|at| i64::try_from(at).ok()))
      }
      (Ty::List(..), "index" | "count", _) => Ty::Int(None),
      (Ty::List(elem, items), "reverse", []) => {
        let items = items.as_ref().map(|items| {
          let mut items = items.clone();
          items.reverse();
          items
        });
        updated = Some(Ty::List(elem.clone(), items));
        Ty::None
      }
      // In an order that is not followed.
      (Ty::List(elem, _), "sort" | "reverse", _) => {
        updated = Some(Ty::List(elem.clone(), None));
        Ty::None
      }
      (Ty::List(elem, items), "copy", []) => self.alloc(Ty::List(elem.clone(), items.clone())),
      _ => return None,
    };
    Some((result, updated))
  }

  /// The same of a dict (Library Reference, "Mapping Types"), `receiver_ty` as the call reaches it.
  fn dict_method(
    &mut self,
    receiver_ty: &Ty,
    contents: &Ty,
    method: &str,
    args: &[Ty],
  ) -> Option<(Ty, Option<Ty>)> {
    let mut updated = None;
    let result = match (contents, method, args) {
      // What a dict holds under a key it is known by, or the default.
      (dict @ Ty::Dict { .. }, "get", [wanted, ..])
        if args.len() <= 2 && find(dict, wanted, &|key: &Ty| self.dict_key(key)).is_some() =>
      {
        let default = args.get(1).cloned().unwrap_or(Ty::None);
        match find(dict, wanted, &|key: &Ty| self.dict_key(key)) {
          Some(Found::Present(value)) => value,
          Some(Found::Maybe(value)) => Ty::union([value, default]),
          _ => default,
        }
      }
      (
        Ty::Dict {
          key,
          value,
          entries: Some(entries),
          ..
        },
        "pop",
        [wanted, ..],
      ) if args.len() <= 2
        && match look_up(entries, wanted, &|key: &Ty| self.dict_key(key)) {
          Some(Found::Present(_) | Found::Maybe(_)) => true,
          Some(Found::Absent) => args.len() == 2,
          None => false,
        } =>
      {
        let found = look_up(entries, wanted, &|key: &Ty| self.dict_key(key));
        if found != Some(Found::Absent) {
          let left = take_entry(Some(entries), wanted, &|key: &Ty| self.dict_key(key));
          updated = Some(holding_just(left).unwrap_or_else(|left| Ty::Dict {
            key: removed(key),
            value: removed(value),
            entries: left,
            known: None,
          }));
        }
        match (found, args.get(1)) {
          (Some(Found::Present(value)), _) => value,
          (Some(Found::Maybe(value)), Some(default)) => Ty::union([value, default.clone()]),
          (Some(Found::Maybe(value)), None) => value,
          (_, default) => default.cloned().unwrap_or(Ty::External),
        }
      }
      (
        Ty::Dict {
          key,
          value,
          entries: Some(entries),
          ..
        },
        "setdefault",
        [wanted, default],
      ) if look_up(entries, wanted, &|key: &Ty| self.dict_key(key)).is_some() => {
        let found = look_up(entries, wanted, &|key: &Ty| self.dict_key(key));
        let (result, put) = match found {
          Some(Found::Present(value)) => (value, None),
          Some(Found::Maybe(value)) => {
            let either = Ty::union([value, default.clone()]);
            (either.clone(), Some(either))
          }
          _ => (default.clone(), Some(default.clone())),
        };
        if let Some(put) = put {
          updated = Some(Ty::Dict {
            key: added(key, wanted),
            value: added(value, default),
            entries: put_entry(Some(entries), wanted, &put, &|key: &Ty| self.dict_key(key)),
            known: None,
          });
        }
        result
      }
      // A key that is none of those the dict may hold gives the default.
      (Ty::Dict { key, .. }, "get", [wanted]) if certainly_absent(key, wanted) => Ty::None,
      (Ty::Dict { key, .. }, "get", [wanted, default]) if certainly_absent(key, wanted) => {
        default.clone()
      }
      (Ty::Dict { value, .. }, "get", [_]) => either(value, Ty::None),
      (Ty::Dict { value, .. }, "get", [_, default]) => either(value, default.clone()),
      // Nothing is taken out, and the default comes back.
      (Ty::Dict { key, .. }, "pop", [wanted, default]) if certainly_absent(key, wanted) => {
        default.clone()
      }
      (
        Ty::Dict {
          key,
          value,
          entries,
          known,
        },
        "pop",
        [wanted] | [wanted, _],
      ) => {
        let found = find(contents, wanted, &|key: &Ty| self.dict_key(key));
        let left = take_entry(entries.as_deref(), wanted, &|key: &Ty| self.dict_key(key));
        updated = Some(holding_just(left).unwrap_or_else(|left| Ty::Dict {
          key: removed(key),
          value: removed(value),
          entries: left,
          known: taken_from_known(known.as_deref(), wanted, &|key: &Ty| self.dict_key(key)),
        }));
        match (found, args) {
          (Some(Found::Present(value)), _) | (Some(Found::Maybe(value)), [_]) => value,
          (Some(Found::Maybe(value)), [_, default]) => Ty::union([value, default.clone()]),
          (_, [_, default]) => either(value, default.clone()),
          _ => value.read_element(),
        }
      }
      (Ty::Dict { .. }, "keys", []) => Ty::View(Box::new(receiver_ty.clone()), ViewOf::Keys),
      (Ty::Dict { .. }, "values", []) => Ty::View(Box::new(receiver_ty.clone()), ViewOf::Values),
      (Ty::Dict { .. }, "items", []) => Ty::View(Box::new(receiver_ty.clone()), ViewOf::Items),
      (
        Ty::Dict {
          key,
          value,
          entries,
          known,
        },
        "setdefault",
        [new_key, default],
      ) => {
        // What it held under any key, it holds still.
        let mut held = without_objects(entries.as_deref().or(known.as_deref()));
        let result = match find(contents, new_key, &|key: &Ty| self.dict_key(key)) {
          Some(Found::Present(value)) => value,
          Some(Found::Maybe(value)) => Ty::union([value, default.clone()]),
          _ => either(value, default.clone()),
        };
        // A key it may not have held is put in, with the default.
        for (name, entry) in held.iter_mut().filter(|(_, entry)| !entry.present) {
          if may_be_key(new_key, name) {
            entry.value = entry.value.join(default);
          }
        }
        if let Some(name) = self.dict_key(new_key).filter(|name| !matches!(name, Key::Object(..))) {
          let entry = Entry {
            value: result.clone(),
            present: true,
          };
          held.insert(name, entry);
        }
        updated = Some(Ty::Dict {
          key: added(key, new_key),
          value: added(value, default),
          entries: None,
          known: still_known(held),
        });
        result
      }
      (
        Ty::Dict {
          key,
          value,
          entries,
          ..
        },
        "update",
        [other],
      ) if matches!(self.load(other), Ty::Dict { .. }) => {
        let other = self.load(other);
        let Ty::Dict {
          key: k,
          value: v,
          entries: e,
          ..
        } = &other
        else {
          unreachable!("checked by the guard");
        };
        // Entries are added, and existing ones may be replaced: with each known, the dict
        // holds what they hold. Otherwise no key goes (Library Reference, `dict.update`): the
        // keys are those of both, as `d[key] = value` leaves them.
        updated = Some(match updated_entries(entries.as_deref(), e.as_deref()) {
          Some(entries) => Ty::dict_of(entries.into_inner()),
          None => Ty::Dict {
            key: added(key, k),
            value: replaced(value, v),
            entries: None,
            known: updated_known(contents, &other),
          },
        });
        Ty::None
      }
      (Ty::Dict { .. }, "clear", []) => {
        updated = Some(Ty::dict_of(Entries::default()));
        Ty::None
      }
      (Ty::Dict { .. }, "copy", []) => {
        let copy = self.alloc(contents.clone());
        // A `defaultdict`'s or an `OrderedDict`'s copy is one too, a `defaultdict`'s with the
        // same factory.
        if let (Ty::Ref(original), Ty::Ref(made)) = (receiver_ty, &copy)
          && let Some(kind) = self.dict_kind(*original)
        {
          self.dict_kinds.insert(made.id, kind);
        }
        copy
      }
      _ => return None,
    };
    Some((result, updated))
  }

  /// A method not known, which may do anything to a mutable collection, and keep what it is given: what
  /// it may give, and what the collection is then.
  fn unknown_method(&mut self, contents: &Ty, args: &[Ty]) -> (Ty, Option<Ty>) {
    for arg in args {
      self.forget_held(arg);
    }
    let mut forgotten = contents.clone();
    forgotten.forget_contents();
    // It may give what the collection holds (`items.__getitem__(index)`).
    let gives = match contents {
      Ty::List(item, _) => item_or_slice(item),
      _ => Ty::External,
    };
    (gives, Some(forgotten))
  }
}

/// The positions a slice with these bounds picks from a sequence of `len` items, in order, as
/// Python works them out: negative bounds count from the end, bounds past either end are moved
/// to it, and a negative step goes backwards from the end. `None` for a step of zero.
fn slice_positions(len: usize, bounds: [Option<i64>; 3]) -> Option<Vec<usize>> {
  let (mut at, stop, step) = slice_range(len, bounds)?;
  let mut picked = Vec::new();
  while if step > 0 { at < stop } else { at > stop } {
    picked.push(usize::try_from(at).ok()?);
    at = at.saturating_add(step);
  }
  Some(picked)
}

/// The start, stop and step those positions go by, as `slice.indices` gives them.
fn slice_range(len: usize, [start, stop, step]: [Option<i64>; 3]) -> Option<(i64, i64, i64)> {
  let step = step.unwrap_or(1);
  let len = i64::try_from(len).ok()?;
  // The first position there is and the one past the last, the way the step goes.
  let (low, high) = match step {
    0 => return None,
    1.. => (0, len),
    _ => (-1, len - 1),
  };
  let adjust = |bound: i64| {
    let bound = if bound < 0 { bound.saturating_add(len) } else { bound };
    bound.clamp(low, high)
  };
  let (first, last) = if step > 0 { (low, high) } else { (high, low) };
  Some((start.map_or(first, adjust), stop.map_or(last, adjust), step))
}

impl TyCheck<'_> {
  /// Gives up on what each object among `members` holds: one of them, not known which, was
  /// changed.
  fn forget_members(&mut self, members: &[Ty]) {
    for member in members {
      match member {
        Ty::Ref(object) => self.scope.heap.forget(*object),
        // Any of its names may be what was changed.
        Ty::Namespace(_) => self.namespaces_handed_on(member),
        _ => {}
      }
    }
  }
}
