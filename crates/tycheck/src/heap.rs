//! The object store: what every instance, list, set and dict holds, kept once.
//!
//! A value in the program state that is a mutable object is a [`Ty::Ref`] into the store, so two
//! names for one object are two references to one slot and a change through either is seen
//! through both. The store is part of a [`crate::scope::Scope`]: each control-flow path has its
//! own, and they are joined where the paths meet.
//!
//! Copying a store is cheap and so is changing a copy, however many objects there are: the
//! slots are in a tree that copies share, and each store remembers which slots it wrote, so that
//! joining two stores only looks at what either changed since they were one.

use crate::ty::SetKind;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::hash::{HashMap, HashSet};
use crate::ty::{ObjId, ObjectKind, ObjectRef, Ty};

/// The next unused object name. Shared by every store, so that two paths never give the same
/// name to different objects.
static NEXT_OBJECT: AtomicU32 = AtomicU32::new(1);

/// How many objects any store has forgotten so far without losing them for good (see
/// [`Heap::forget`]): what they hold may be known again once written.
pub fn objects_forgotten() -> u64 {
  FORGOTTEN.with(std::cell::Cell::get)
}

thread_local! {
  /// How many times a store has given up on every object it had, or taken to showing them
  /// without what they hold: see [`forgettings`].
  static FORGETTINGS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
  /// How many objects have been forgotten without being lost (see [`objects_forgotten`]).
  static FORGOTTEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
  /// How many module bodies other than the program's own file are running: a write made
  /// meanwhile is made by importing a module, as any program importing it would (see
  /// [`Heap::put_back_changes`]).
  static IMPORTING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The body of a module being imported starts running: its writes are counted as made by
/// importing it, until [`leave_importing`].
pub fn enter_importing() {
  IMPORTING.with(|depth| depth.set(depth.get() + 1));
}

/// See [`enter_importing`].
pub fn leave_importing() {
  IMPORTING.with(|depth| depth.set(depth.get().saturating_sub(1)));
}

/// Counts one more time a store gave up on every object, or took to showing them without what
/// they hold.
fn note_forgetting() {
  FORGETTINGS.with(|count| count.set(count.get() + 1));
}

/// How many times, so far, a store gave up on every object it had or took to showing them
/// without what they hold. A call during which this moves did something to the whole store
/// that what it wrote does not tell: given up again, the store may look the same.
pub fn forgettings() -> u64 {
  FORGETTINGS.with(std::cell::Cell::get)
}

fn fresh_id() -> ObjId {
  NEXT_OBJECT.fetch_add(1, Ordering::Relaxed)
}

/// Where an object is made: the module, and the expression being worked out in it.
pub type MadeAt = (usize, u32);

thread_local! {
  /// The expression being worked out, where an object made now is made.
  static MADE_AT: std::cell::Cell<MadeAt> = const { std::cell::Cell::new((usize::MAX, 0)) };
  /// While a silent pass through a loop is inferred: each object made in it so far, of what
  /// kind, and where.
  static MADE_IN_PASS: std::cell::RefCell<Option<Vec<(ObjectRef, MadeAt)>>> =
    const { std::cell::RefCell::new(None) };
}

/// Notes `object`, made now, among those the current silent pass through a loop made, if one
/// is being inferred.
fn note_made(object: ObjectRef) {
  MADE_IN_PASS.with(|made| {
    if let Some(made) = made.borrow_mut().as_mut() {
      made.push((object, MADE_AT.with(std::cell::Cell::get)));
    }
  });
}

/// Objects made from now on are made at `at`, until [`leave_expression`] with what this
/// returns.
pub fn enter_expression(at: MadeAt) -> MadeAt {
  MADE_AT.with(|made_at| made_at.replace(at))
}

/// Back to the expression [`enter_expression`] returned.
pub fn leave_expression(previous: MadeAt) {
  MADE_AT.with(|made_at| made_at.set(previous));
}

/// A silent pass through a loop begins: the objects made in it are noted, with where each was
/// made, for [`end_pass`]. Returns what to hand it.
pub fn begin_pass() -> Option<Vec<(ObjectRef, MadeAt)>> {
  MADE_IN_PASS.with(|made| made.replace(Some(Vec::new())))
}

/// Notes `made`, objects a silent pass through a loop made that are not in the state it ends
/// in (they left the loop by `return`, `break` or an exception), among those the pass through
/// the loop around it made, if one is being inferred: that loop's state may have them.
pub fn pass_on(made: Vec<(ObjectRef, MadeAt)>) {
  MADE_IN_PASS.with(|outer| {
    if let Some(outer) = outer.borrow_mut().as_mut() {
      outer.extend(made);
    }
  });
}

/// The objects the pass [`begin_pass`] began made, in the order made, each with where.
pub fn end_pass(outer: Option<Vec<(ObjectRef, MadeAt)>>) -> Vec<(ObjectRef, MadeAt)> {
  MADE_IN_PASS
    .with(|made| made.replace(outer))
    .unwrap_or_default()
}

/// Counts the writes made to any store, so that a write can be told to be later than a
/// [`Mark`].
static NEXT_WRITE: AtomicU64 = AtomicU64::new(1);

/// The number the next write to any store will have: what is written from now on is numbered
/// at least this.
pub fn next_write() -> u64 {
  NEXT_WRITE.load(Ordering::Relaxed)
}

/// A moment in the run: the objects that existed then are the ones named below `next_object`,
/// and a write made since has a number of at least `next_write`.
#[derive(Debug, Clone, Copy)]
pub struct Mark {
  next_object: ObjId,
  next_write: u64,
}

impl Mark {
  /// Whether object `id` was made after this moment.
  pub fn made_since(&self, id: ObjId) -> bool {
    id >= self.next_object
  }

  pub fn now() -> Mark {
    Mark {
      next_object: NEXT_OBJECT.load(Ordering::Relaxed),
      next_write: NEXT_WRITE.load(Ordering::Relaxed),
    }
  }
}

/// How deep objects that stand for several others may be folded into one another before the
/// result is given up on.
const MAX_FOLD_DEPTH: usize = 8;

/// The groups of objects that one [`Heap::compact`] folds.
#[derive(Default)]
struct Folding {
  /// Those being folded right now, outermost first, each with the object they are folded into. An
  /// object that refers to itself leads back to its own group.
  underway: Vec<(Vec<ObjId>, ObjId)>,
  /// Those folded already. Objects that refer to one another (a tree's elements, each with its
  /// parent and the ones before and after it) lead to the same few groups by every path through
  /// them, and there are as many paths as attributes and classes multiplied at each step.
  done: Vec<Folded>,
}

/// A group of objects that has been folded.
struct Folded {
  /// Each object of the group but the one they are folded into, with what it held then.
  members: Vec<(ObjId, Rc<Slot>)>,
  into: ObjId,
}

impl Folding {
  /// The object that `ids` were folded into, if folding them again would give what it did: that
  /// object is among them, or they are the whole group, and each other one is still as it was.
  fn done(&self, ids: &[ObjId], heap: &Heap) -> Option<ObjId> {
    let folded = self.done.iter().rev().find(|folded| {
      let as_it_was = |id: &ObjId| {
        *id == folded.into
          || folded
            .members
            .iter()
            .any(|(member, slot)| member == id && heap.slot(*id).is_some_and(|now| Rc::ptr_eq(now, slot)))
      };
      (ids.contains(&folded.into) || ids.len() == folded.members.len()) && ids.iter().all(as_it_was)
    })?;
    Some(folded.into)
  }
}

/// How many types a value shown outside the store may be made of.
const MAX_DETACHED_SIZE: usize = 1_000;

/// How many objects one that stands for several is known to stand for before which they are is no
/// longer followed.
const MAX_ORIGINS: usize = 64;

/// Which objects one in the store may be, as the numbers they had when they were made (3.1: an
/// object's identity never changes once it has been created). Two in the store may be one object
/// only if they have one of these in common. What a pass through a loop makes takes the number of
/// what the pass before made in the same place (see [`Heap::rename_made`]), here too: that number
/// then stands for whatever is made there.
///
/// A pass may be left in several states (by `return`, `break` or an exception), of which only the
/// one at its end has its objects renamed: the numbers are looked up in [`RENAMED`] wherever two
/// sets are compared or put together.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Origins {
  /// The one with its own number.
  Own,
  /// Any of these, in order, each once.
  These(Rc<[ObjId]>),
  /// Any that has been folded into one that stands for several: too many to follow.
  Many,
}

thread_local! {
  /// The number an object made in a pass through a loop goes by, where another pass made one in
  /// the same place: that one's, or that one's in turn.
  static RENAMED: std::cell::RefCell<crate::hash::HashMap<ObjId, ObjId>> = Default::default();
  /// The [`origin_bit`]s of the numbers that go by each number that others go by, its own among
  /// them.
  static RENAMED_BITS: std::cell::RefCell<crate::hash::HashMap<ObjId, u64>> = Default::default();
}

/// The bit of [`Branch::origins`] for objects that may be the one numbered `id`. Objects made one
/// after the other mostly share it, as they do the branch they are under.
fn origin_bit(id: ObjId) -> u64 {
  1 << ((id >> BITS) % 64)
}

/// The bits of every number that goes by `name`, which goes by itself.
fn bits_of_name(name: ObjId) -> u64 {
  RENAMED_BITS.with(|bits| bits.borrow().get(&name).copied().unwrap_or(origin_bit(name)))
}

/// The number `id` goes by (see [`RENAMED`]).
fn goes_by(id: ObjId) -> ObjId {
  RENAMED.with(|renamed| {
    let renamed = renamed.borrow();
    let mut id = id;
    while let Some(name) = renamed.get(&id) {
      id = *name;
    }
    id
  })
}

/// `a` and `b` go by one number from now on: the lower, so that none is ever looked up in a circle.
fn go_by_one(a: ObjId, b: ObjId) {
  let (a, b) = (goes_by(a), goes_by(b));
  if a != b {
    let both = bits_of_name(a) | bits_of_name(b);
    RENAMED_BITS.with(|bits| bits.borrow_mut().insert(a.min(b), both));
    RENAMED.with(|renamed| renamed.borrow_mut().insert(a.max(b), a.min(b)));
  }
}

impl Origins {
  /// Those of the object named `id`, added to `found`. `false` if they are not followed.
  fn collect(&self, id: ObjId, found: &mut Vec<ObjId>) -> bool {
    match self {
      Origins::Own => found.push(goes_by(id)),
      Origins::These(ids) => found.extend(ids.iter().map(|id| goes_by(*id))),
      Origins::Many => return false,
    }
    true
  }

  /// `ids`, as those of the object named `id`.
  fn of(id: ObjId, mut ids: Vec<ObjId>) -> Origins {
    ids.sort_unstable();
    ids.dedup();
    match ids.as_slice() {
      [one] if *one == id => Origins::Own,
      ids if ids.len() > MAX_ORIGINS => Origins::Many,
      _ => Origins::These(ids.into()),
    }
  }

  /// Those of every one of `parts`, each with its number, as those of the object named `id`.
  fn joined<'a>(id: ObjId, parts: impl IntoIterator<Item = (ObjId, &'a Origins)>) -> Origins {
    let mut found = Vec::new();
    for (id, origins) in parts {
      if !origins.collect(id, &mut found) {
        return Origins::Many;
      }
    }
    Origins::of(id, found)
  }

  /// With each number changed by `rename`, as those of the object then named `id`.
  fn renamed(&self, id: ObjId, rename: &impl Fn(ObjId) -> ObjId) -> Origins {
    match self {
      Origins::These(ids) => Origins::of(id, ids.iter().map(|id| rename(*id)).collect()),
      other => other.clone(),
    }
  }

  /// The bits of [`Branch::origins`] for the object named `id`, whose these are.
  fn bits(&self, id: ObjId) -> u64 {
    match self {
      Origins::Own => origin_bit(id),
      Origins::These(ids) => ids.iter().fold(0, |bits, id| bits | origin_bit(*id)),
      Origins::Many => u64::MAX,
    }
  }

  /// Whether the object named `id`, whose these are, may be one of `wanted`, which is in order,
  /// each by the number it goes by.
  fn any_of(&self, id: ObjId, wanted: &[ObjId]) -> bool {
    match self {
      Origins::Own => wanted.binary_search(&goes_by(id)).is_ok(),
      Origins::These(ids) => ids.iter().any(|id| wanted.binary_search(&goes_by(*id)).is_ok()),
      Origins::Many => true,
    }
  }
}

#[derive(Debug, Clone)]
struct Slot {
  /// What the object holds: a [`Ty::Instance`], [`Ty::List`], [`Ty::Set`] or [`Ty::Dict`], or
  /// [`Ty::External`] for an instance nothing is known about any more.
  ty: Ty,
  /// It stands for any object of its class or kind rather than exactly one, as a value does
  /// that is one object on one path and another on a second. Nothing can be said to have been
  /// replaced in it: a write only adds what the object may hold.
  summary: bool,
  /// The number of the write that put this here.
  written: u64,
  /// Something the checker does not follow holds the object and can change it at any time:
  /// nothing can be said about what it holds, now or later.
  lost: bool,
  /// When it was made, as the number an object made then gets: the latest of the objects it
  /// stands for. One that stands for any of its kind stands only for objects there were when it
  /// was made (3.1: a value is the object it was when it was obtained), so not for one made
  /// after it, which is exactly one (see [`Heap::may_be_any_of`]).
  born: ObjId,
  /// What it is was taken on trust from an annotation; see [`Ty::Declared`].
  declared: bool,
  /// What it is was once, whatever has been written into it since: which object it is, and what
  /// else it has, is still on trust. What it was declared to hold then: what it holds once code
  /// not followed may have changed it, which is on trust as well.
  once_declared: Option<Rc<Ty>>,
  /// Of an object that is exactly one: it has been folded into one that stands for several
  /// (see [`Heap::compact`]), which is then also this object.
  folded: bool,
  /// Of an object that stands for several: it stands only for the objects folded into it,
  /// not for any of its kind (as a value from outside the program state does).
  closed: bool,
  /// Which objects it may be. Says nothing of one that stands for any of its kind.
  origins: Origins,
  /// The group of alternatives it is one of, by its first object; see [`Heap::alternatives_of`].
  group: Option<ObjId>,
  /// Made for one expression that only reads it (`obj.__dict__` in `obj.__dict__.copy()`),
  /// and held by nothing else: no other value may be it, so it is never among the objects found
  /// by kind (see [`Heap::objects_which`]), which are found as what some other value may be. Were
  /// it handed to code that is not followed, it would be lost, by reference, as any object is.
  private: bool,
  /// Why what it holds was given up on, when the run explains that (see [`explaining`]).
  /// Not part of what it holds: two slots that differ only in this are the same.
  why: Option<Rc<GivenUp>>,
}

impl Slot {
  /// Whether [`Heap::forget`] would leave it as it is: what a declared object is declared to be is
  /// not something to forget, and there is nothing to forget of one already given up on.
  fn settled(&self) -> bool {
    self.declared || self.lost || admits_anything(&self.ty)
  }
}

/// When it was written is not part of what an object holds.
impl PartialEq for Slot {
  fn eq(&self, other: &Slot) -> bool {
    self.ty == other.ty
      && self.summary == other.summary
      && self.lost == other.lost
      && self.declared == other.declared
      && self.once_declared.is_some() == other.once_declared.is_some()
      && self.folded == other.folded
      && self.closed == other.closed
      && self.origins == other.origins
      && self.group == other.group
      && self.private == other.private
  }
}

const BITS: u32 = 5;
const WIDTH: usize = 1 << BITS;
const LEVELS: u32 = 6;

/// A map from object names to slots that shares structure between copies.
#[derive(Debug, Clone)]
enum Node {
  Branch(Rc<Branch>),
  /// A slot, with what a search by kind asks of it, kept here, where it costs no room, so that
  /// the search need not read the slot to pass over it.
  Leaf(Rc<Slot>, Meta),
}

/// What a search of the store by kind (see [`Heap::objects_which_now`]) asks of a slot: its
/// flags, and [`kind_of`] what it holds, where that fits.
#[derive(Debug, Clone, Copy)]
struct Meta(u32);

impl Meta {
  const SUMMARY: u32 = 1;
  const CLOSED: u32 = 1 << 1;
  const FOLDED: u32 = 1 << 2;
  const PRIVATE: u32 = 1 << 3;
  /// It holds [`Ty::External`].
  const EXTERNAL: u32 = 1 << 4;
  /// The kind is not in it (a class numbered too high): ask the slot.
  const UNCODED: u32 = 1 << 5;
  /// There is nothing in it to forget (see [`Slot::settled`]).
  const SETTLED: u32 = 1 << 6;
  const KIND_SHIFT: u32 = 8;

  fn of(slot: &Slot) -> Meta {
    let mut bits = 0;
    for (set, bit) in [
      (slot.summary, Meta::SUMMARY),
      (slot.closed, Meta::CLOSED),
      (slot.folded, Meta::FOLDED),
      (slot.private, Meta::PRIVATE),
      (matches!(slot.ty, Ty::External), Meta::EXTERNAL),
      (slot.settled(), Meta::SETTLED),
    ] {
      if set {
        bits |= bit;
      }
    }
    match kind_code(kind_of(&slot.ty)) {
      Some(code) => bits |= code << Meta::KIND_SHIFT,
      None => bits |= Meta::UNCODED,
    }
    Meta(bits)
  }

  fn has(self, bit: u32) -> bool {
    self.0 & bit != 0
  }

  /// The [`Branch::unsettled_kinds`] of the slot.
  fn unsettled_kinds(self, slot: &Slot) -> u64 {
    match self.has(Meta::SETTLED) || self.has(Meta::PRIVATE) {
      true => 0,
      false => kind_bits(&slot.ty),
    }
  }

  /// Whether [`kind_of`] what the slot holds is `kind`, whose [`kind_code`] is `code`.
  fn is_kind(self, slot: &Slot, kind: ObjectKind, code: Option<u32>) -> bool {
    match code {
      Some(code) if !self.has(Meta::UNCODED) => self.0 >> Meta::KIND_SHIFT == code,
      _ => kind_of(&slot.ty) == Some(kind),
    }
  }
}

/// A number for each of `kind`, `None` among them, that fits beside a slot's flags in a
/// [`Meta`]; `None` for an instance of a class numbered too high for that.
fn kind_code(kind: Option<ObjectKind>) -> Option<u32> {
  const LIMIT: usize = 1 << (32 - Meta::KIND_SHIFT);
  Some(match kind {
    None => 0,
    Some(ObjectKind::List) => 1,
    Some(ObjectKind::Set(SetKind::Set)) => 2,
    Some(ObjectKind::Dict) => 3,
    Some(ObjectKind::Plain) => 4,
    Some(ObjectKind::FunctionDict) => 5,
    Some(ObjectKind::Set(SetKind::Frozen)) => 6,
    Some(ObjectKind::Instance(class)) if class < LIMIT - 7 => 7 + class as u32,
    Some(ObjectKind::Instance(_)) => return None,
  })
}

#[derive(Debug, Clone)]
struct Branch {
  /// Which kinds of object are under it (see [`kind_bits`]), and which kinds of object that
  /// stands for several and is not closed (see [`Slot::closed`]), so that a search for objects of a kind can skip the parts of the tree that have none. A slot
  /// that changes leaves its old bits set: the bits may say a kind is there that is not, never
  /// the reverse.
  kinds: u64,
  open_summary_kinds: u64,
  /// Which kinds of object that stands for several or has been folded into one that does: the
  /// only ones [`Which::Shared`] and [`Which::AnyOf`] can find.
  shared_kinds: u64,
  /// Which objects those may be (see [`origin_bit`]): a search for the ones that may be some object
  /// skips the parts of the tree where none may. Like the kinds, it may say too much.
  origins: u64,
  /// Which kinds of object with something left to forget: exactly, unlike the others, since most
  /// objects are given up on in the end.
  unsettled_kinds: u64,
  /// The latest write (see [`Slot::written`]) of a slot under it, or of one that was there: a
  /// search for what was written since some write skips the parts of the tree with none.
  latest: u64,
  children: Vec<Option<Node>>,
}

/// Which objects a search of the store for objects of a kind finds.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Which {
  All,
  /// Those that stand for several and are not closed.
  OpenSummaries,
  /// Those that stand for several, and those that have been folded into one: what one that
  /// stands for several, closed, may be, when which objects those are is not followed.
  Shared,
  /// Those that may be one of these objects, which are in order (see [`Heap::may_be_one`]).
  AnyOf(Rc<[ObjId]>),
}

/// Which of the objects a search would find it gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Among {
  All,
  /// Only those that are not settled (see [`Slot::settled`]): mostly a few of very many.
  Unsettled,
}

/// The bit of [`Branch::kinds`] for an instance given up on, which no longer says its class.
const UNKNOWN_BIT: u64 = 1 << 3;
/// How many bits stand for the instances of a class; classes whose numbers are equal modulo
/// this share one.
const CLASS_BITS: usize = 60;

/// The bit of [`Branch::kinds`] for objects of `kind`.
fn kind_bit(kind: ObjectKind) -> u64 {
  match kind {
    ObjectKind::List => 1,
    ObjectKind::Set(_) => 1 << 1,
    ObjectKind::Dict => 1 << 2,
    // Shares the bit of an instance given up on: a search may find a few slots too many.
    ObjectKind::Plain => UNKNOWN_BIT,
    // Never found by kind: see `Slot::private`.
    ObjectKind::FunctionDict => 0,
    ObjectKind::Instance(class) => 1 << (4 + class % CLASS_BITS),
  }
}

/// The bits of [`Branch::kinds`] for a slot holding `ty`.
fn kind_bits(ty: &Ty) -> u64 {
  match kind_of(ty) {
    Some(kind) => kind_bit(kind),
    None if matches!(ty, Ty::External) => UNKNOWN_BIT,
    None => 0,
  }
}

fn index(id: ObjId, level: u32) -> usize {
  ((id >> (BITS * (LEVELS - 1 - level))) as usize) & (WIDTH - 1)
}

fn get(mut node: Option<&Node>, id: ObjId) -> Option<&Rc<Slot>> {
  for level in 0..LEVELS {
    match node? {
      Node::Branch(branch) => node = branch.children[index(id, level)].as_ref(),
      Node::Leaf(..) => return None,
    }
  }
  match node? {
    Node::Leaf(slot, _) => Some(slot),
    Node::Branch(_) => None,
  }
}

fn insert(node: &mut Option<Node>, id: ObjId, level: u32, slot: Rc<Slot>) {
  if level == LEVELS {
    let meta = Meta::of(&slot);
    *node = Some(Node::Leaf(slot, meta));
    return;
  }
  let branch = node.get_or_insert_with(|| {
    Node::Branch(Rc::new(Branch {
      kinds: 0,
      open_summary_kinds: 0,
      shared_kinds: 0,
      origins: 0,
      unsettled_kinds: 0,
      latest: 0,
      children: vec![None; WIDTH],
    }))
  });
  if let Node::Branch(branch) = branch {
    let branch = Rc::make_mut(branch);
    branch.latest = branch.latest.max(slot.written);
    // One held by nothing else is not to be found by kind.
    let bits = match slot.private {
      true => 0,
      false => kind_bits(&slot.ty),
    };
    branch.kinds |= bits;
    if slot.summary || slot.folded {
      branch.shared_kinds |= bits;
      // One that stands for any of its kind may be any object.
      branch.origins |= match slot.summary && !slot.closed {
        true => u64::MAX,
        false => slot.origins.bits(id),
      };
    }
    if slot.summary && !slot.closed {
      branch.open_summary_kinds |= bits;
    }
    let child = &mut branch.children[index(id, level)];
    let unsettled = |child: &Option<Node>| match child {
      Some(Node::Branch(branch)) => branch.unsettled_kinds,
      Some(Node::Leaf(slot, meta)) => meta.unsettled_kinds(slot),
      None => 0,
    };
    let before = unsettled(child);
    insert(child, id, level + 1, slot);
    let after = unsettled(child);
    branch.unsettled_kinds = match before & !after {
      0 => branch.unsettled_kinds | after,
      _ => branch.children.iter().fold(0, |kinds, child| kinds | unsettled(child)),
    };
  }
}

/// One write to the store, linked to the one before it. Two stores that were once one share
/// the writes made up to then.
#[derive(Debug)]
struct Write {
  id: ObjId,
  depth: u32,
  /// Its number among all writes, and whether a module was being imported when it was made.
  number: u64,
  importing: bool,
  before: Option<Rc<Write>>,
}

impl Drop for Write {
  // The chain can be long; dropping it link by link must not recurse.
  fn drop(&mut self) {
    let mut before = self.before.take();
    while let Some(write) = before {
      match Rc::try_unwrap(write) {
        Ok(mut write) => before = write.before.take(),
        Err(_) => break,
      }
    }
  }
}

/// The objects written by either of two stores since they were one.
fn diverged(a: &Option<Rc<Write>>, b: &Option<Rc<Write>>) -> Vec<ObjId> {
  let (mut a, mut b) = (a.as_ref(), b.as_ref());
  let mut ids = Vec::new();
  loop {
    match (a, b) {
      (None, None) => break,
      (Some(x), Some(y)) if Rc::ptr_eq(x, y) => break,
      (Some(x), Some(y)) if x.depth < y.depth => {
        ids.push(y.id);
        b = y.before.as_ref();
      }
      (Some(x), _) => {
        ids.push(x.id);
        a = x.before.as_ref();
      }
      (None, Some(y)) => {
        ids.push(y.id);
        b = y.before.as_ref();
      }
    }
  }
  ids.sort_unstable();
  ids.dedup();
  ids
}

fn kind_of(ty: &Ty) -> Option<ObjectKind> {
  match ty {
    Ty::Instance { class, .. } => Some(ObjectKind::Instance(*class)),
    Ty::List(_, _) => Some(ObjectKind::List),
    Ty::Set(kind, ..) => Some(ObjectKind::Set(*kind)),
    Ty::Dict { .. } => Some(ObjectKind::Dict),
    Ty::StubInstance(stub, arguments) if &*stub.name == "builtins.object" && arguments.is_empty() => {
      Some(ObjectKind::Plain)
    }
    _ => None,
  }
}

/// What an object of this kind holds when nothing is known about it: an instance is `Unknown`
/// altogether, and a collection keeps its kind but may contain anything.
fn unknown(kind: ObjectKind) -> Ty {
  match kind {
    ObjectKind::Instance(_) => Ty::External,
    ObjectKind::List => Ty::List(Box::new(Ty::External), None),
    ObjectKind::Set(kind) => Ty::Set(kind, Box::new(Ty::External), None),
    ObjectKind::Dict => Ty::dict(Ty::External, Ty::External),
    // It holds nothing to lose; what it is is not said here.
    ObjectKind::Plain => Ty::External,
    ObjectKind::FunctionDict => Ty::dict(Ty::External, Ty::External),
  }
}

/// Whether `contents` already allows the object to hold anything: [`unknown`], or that joined
/// with what it held before (a merge with a path that forgot it keeps the objects it may still
/// hold), whose items, keys and values each may be anything. Forgetting it again changes
/// nothing a later merge would not undo; writing it again would only make every merge after
/// it join the two.
fn admits_anything(contents: &Ty) -> bool {
  let anything = |ty: &Ty| match ty {
    Ty::External => true,
    Ty::Union(members) => members.contains(&Ty::External),
    _ => false,
  };
  match contents {
    Ty::List(element, None) | Ty::Set(_, element, None) => anything(element),
    Ty::Dict {
      key,
      value,
      entries: None,
      known: None,
    } => anything(key) && anything(value),
    other => is_unknown(other),
  }
}

/// Whether a value held in an attribute may be anything: not known.
pub fn holds_anything(value: &Ty) -> bool {
  match value {
    Ty::External => true,
    Ty::Union(members) => members.contains(&Ty::External),
    _ => false,
  }
}

/// Whether `contents` is what [`unknown`] gives for some kind: nothing is known of the object.
fn is_unknown(contents: &Ty) -> bool {
  match contents {
    Ty::External => true,
    Ty::List(element, None) | Ty::Set(_, element, None) => **element == Ty::External,
    Ty::Dict {
      key,
      value,
      entries: None,
      known: None,
    } => **key == Ty::External && **value == Ty::External,
    _ => false,
  }
}

/// What an object holds on either of two paths, or at either of two moments.
fn joined_slot(id: ObjId, a: &Slot, b: &Slot) -> Slot {
  let held_elsewhere = a.lost || b.lost;
  Slot {
    ty: if held_elsewhere {
      kind_of(&a.ty)
        .or(kind_of(&b.ty))
        .map_or(Ty::External, unknown)
    } else {
      a.ty.join(&b.ty)
    },
    summary: a.summary || b.summary,
    written: 0,
    lost: held_elsewhere,
    born: a.born.max(b.born),
    declared: a.declared || b.declared,
    once_declared: a.once_declared.clone().or_else(|| b.once_declared.clone()),
    folded: a.folded || b.folded,
    // An object that stands for several on one path only (one made in each pass through a
    // loop, under one name; see `Loops::pass_objects`) stands for what it does there.
    closed: match (a.summary, b.summary) {
      (true, false) => a.closed,
      (false, true) => b.closed,
      _ => a.closed && b.closed,
    },
    origins: match a.origins == b.origins {
      true => a.origins.clone(),
      false => Origins::joined(id, [(id, &a.origins), (id, &b.origins)]),
    },
    group: a.group.or(b.group),
    private: a.private || b.private,
    // Given up on on either path: why, on the first that was.
    why: a.why.clone().or_else(|| b.why.clone()),
  }
}

/// The most stores kept for [`held_since`]. Past it the outermost statement still kept for is
/// given up, its stores being the most: of what it left part way, only which objects it stored
/// to is kept, and they are forgotten.
const MOST_HELD: usize = 1 << 16;

/// Something a name is bound in, with the name, that code run by a statement may bind and the
/// code around the statement may see.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Place {
  Class(usize, String),
  /// A module's variable.
  Module(usize, String),
  /// A variable of a function's run, by its activation.
  Run(u32, String),
}

/// A store: the object, what it held before and what it holds after.
type Store = (ObjId, Option<Rc<Slot>>, Rc<Slot>);

/// The stores made while statements a handler may start part way through run (see
/// [`holding`]): on every path, those that raise among them.
#[derive(Default)]
pub struct Held {
  /// For each such statement running, outermost first: where its stores begin in `log`.
  running: Vec<Holding>,
  log: Vec<Store>,
  /// How many times something that was there when the innermost such statement began was
  /// stored to, or a place bound.
  changes: u64,
}

struct Holding {
  start: usize,
  /// The first object made since it began.
  next_object: ObjId,
  /// The objects stored to, once its stores are too many to keep.
  given_up: Option<HashSet<ObjId>>,
  /// Everything each place was given or held before it was.
  places: HashMap<Place, Ty>,
}

impl Held {
  /// Makes room by giving up on the outermost statement still kept for, dropping the stores
  /// only it needed.
  fn make_room(&mut self) {
    let Some(outermost) = self.running.iter().position(|held| held.given_up.is_none()) else {
      return;
    };
    let needed_from = self.running[outermost + 1..]
      .iter()
      .find(|held| held.given_up.is_none())
      .map_or(self.log.len(), |held| held.start);
    let dropped = self.log.drain(..needed_from).map(|(id, ..)| id).collect();
    self.running[outermost].given_up = Some(dropped);
    for held in &mut self.running {
      held.start = held.start.saturating_sub(needed_from);
    }
  }
}

/// What [`held_since`] gives.
pub struct HeldStores {
  stores: Vec<Store>,
  given_up: HashSet<ObjId>,
  pub places: HashMap<Place, Ty>,
  /// The first object made since it began.
  next_object: ObjId,
}

impl HeldStores {
  /// Whether nothing that was there when it began was stored to.
  pub fn is_empty(&self) -> bool {
    let there = |id: ObjId| id < self.next_object;
    self.places.is_empty()
      && !self.stores.iter().any(|(id, ..)| there(*id))
      && !self.given_up.iter().any(|id| there(*id))
  }
}

thread_local! {
  static HELD: std::cell::RefCell<Held> = std::cell::RefCell::new(Held::default());
}

fn note_held(id: ObjId, before: Option<&Rc<Slot>>, after: &Rc<Slot>) {
  HELD.with(|held| {
    let mut held = held.borrow_mut();
    let Some(running) = held.running.last() else {
      return;
    };
    if id < running.next_object {
      held.changes += 1;
    }
    if held.log.len() >= MOST_HELD {
      held.make_room();
    }
    // Every statement running has been given up on: which object is all that is kept.
    if let Some(given_up) = held.running.last_mut().and_then(|held| held.given_up.as_mut()) {
      given_up.insert(id);
      return;
    }
    held.log.push((id, before.cloned(), after.clone()));
  });
}

/// Whether a statement a handler may start part way through is running: what is bound is to be
/// told to [`note_bound`].
pub fn is_holding() -> bool {
  HELD.with(|held| !held.borrow().running.is_empty())
}

/// A count that goes up with each change noted: one that something else than the innermost
/// statement kept for may see.
pub fn changes_noted() -> u64 {
  HELD.with(|held| held.borrow().changes)
}

/// How many stores are kept now: what [`unhold`] goes back to.
pub fn stores_held() -> usize {
  HELD.with(|held| held.borrow().log.len())
}

/// Drops the stores made since `kept` were: they were worked out past where the statement
/// raised, and not made.
pub fn unhold(kept: usize) {
  HELD.with(|held| held.borrow_mut().log.truncate(kept));
}

/// `place`, which held `before`, is given `after`.
pub fn note_bound(place: Place, before: Option<&Ty>, after: &Ty) {
  HELD.with(|held| {
    let mut held = held.borrow_mut();
    let moments = before.into_iter().chain([after]);
    held.changes += 1;
    let Some(running) = held.running.last_mut() else {
      return;
    };
    match running.places.entry(place) {
      std::collections::hash_map::Entry::Occupied(mut held) => {
        for ty in moments {
          if held.get() != ty {
            let joined = Ty::union([held.get().clone(), ty.clone()]);
            held.insert(joined);
          }
        }
      }
      std::collections::hash_map::Entry::Vacant(place) => {
        place.insert(Ty::union(moments.cloned()));
      }
    }
  });
}

/// Starts keeping what each object stored to, and each outer name bound, held before and after,
/// for a statement a handler may start part way through, until [`held_since`].
pub fn holding() {
  HELD.with(|held| {
    let mut held = held.borrow_mut();
    let start = held.log.len();
    held.running.push(Holding {
      start,
      next_object: Mark::now().next_object,
      given_up: None,
      places: HashMap::default(),
    });
  });
}

/// Ends the innermost [`holding`]: the stores made since it began.
pub fn held_since() -> HeldStores {
  end_holding(true).expect("held_since follows holding")
}

/// Ends the innermost [`holding`], whose stores turned out not to be needed.
pub fn drop_held() {
  end_holding(false);
}

fn end_holding(wanted: bool) -> Option<HeldStores> {
  HELD.with(|held| {
    let mut held = held.borrow_mut();
    let Holding {
      start,
      given_up,
      places,
      next_object,
    } = held.running.pop()?;
    let since = wanted.then(|| HeldStores {
      stores: held.log[start..].to_vec(),
      given_up: given_up.clone().unwrap_or_default(),
      places: places.clone(),
      next_object,
    });
    // What it did, the statement around it did.
    let Some(outer) = held.running.last_mut() else {
      held.log.clear();
      return since;
    };
    if let (Some(outer), Some(given_up)) = (&mut outer.given_up, given_up) {
      outer.extend(given_up);
    }
    for (place, ty) in places {
      match outer.places.entry(place) {
        std::collections::hash_map::Entry::Occupied(mut held) => {
          if *held.get() != ty {
            let joined = Ty::union([held.get().clone(), ty]);
            held.insert(joined);
          }
        }
        std::collections::hash_map::Entry::Vacant(place) => {
          place.insert(ty);
        }
      }
    }
    since
  })
}

/// Sets aside what is being kept, for code checked here that does not run here (the body of a
/// `def`, 8.7): what it stores is no part of the statements running. Given back to
/// [`hold_again`].
pub fn hold_apart() -> Held {
  HELD.with(|held| std::mem::take(&mut *held.borrow_mut()))
}

pub fn hold_again(apart: Held) {
  HELD.with(|held| *held.borrow_mut() = apart);
}

#[derive(Debug, Clone, Default)]
pub struct Heap {
  slots: Option<Node>,
  writes: Option<Rc<Write>>,
  /// Every object named below this has been given up on, on this path: see
  /// [`Heap::forget_all`].
  dropped_before: ObjId,
  /// Every object named below this is shown without what it holds, on this path: see
  /// [`Heap::forget_values`].
  stale_before: ObjId,
  /// Objects shown with what they hold all the same: nothing can have changed them since.
  kept_whole: Option<Rc<[ObjId]>>,
  /// Why every object named below `dropped_before` was given up on, when the run explains
  /// that. Not part of the state.
  dropped_why: Option<Rc<GivenUp>>,
}

/// Two stores are the same state if every object either wrote since they were one is the same
/// in both. An object only one of them has is one nothing in the other can refer to.
impl PartialEq for Heap {
  fn eq(&self, other: &Heap) -> bool {
    self.dropped_before == other.dropped_before
      && self.stale_before == other.stale_before
      && self.kept_whole == other.kept_whole
      && diverged(&self.writes, &other.writes).into_iter().all(|id| {
        match (self.slot(id), other.slot(id)) {
          (Some(a), Some(b)) => Rc::ptr_eq(a, b) || a == b,
          _ => true,
        }
      })
  }
}

/// What some objects held in a store, at one moment (see [`Heap::snapshot`]).
#[derive(Debug, Clone)]
pub struct Snapshot {
  slots: Vec<(ObjId, Option<Rc<Slot>>)>,
  dropped_before: ObjId,
  stale_before: ObjId,
}

impl Heap {
  fn slot(&self, id: ObjId) -> Option<&Rc<Slot>> {
    if RECORDING.with(|depth| depth.get() > 0) {
      READ_LOG.with(|log| log.borrow_mut().push(id));
    }
    if id < self.dropped_before {
      return None;
    }
    get(self.slots.as_ref(), id)
  }

  fn put(&mut self, id: ObjId, mut slot: Slot) {
    // Given up on for good: nothing can be said about it again.
    if id < self.dropped_before {
      return;
    }
    if self.slot(id).is_some_and(|existing| **existing == slot) {
      return;
    }
    slot.written = NEXT_WRITE.fetch_add(1, Ordering::Relaxed);
    let number = slot.written;
    let slot = Rc::new(slot);
    note_held(id, get(self.slots.as_ref(), id), &slot);
    insert(&mut self.slots, id, 0, slot);
    let depth = self.writes.as_ref().map_or(0, |write| write.depth + 1);
    self.writes = Some(Rc::new(Write {
      id,
      depth,
      number,
      importing: IMPORTING.with(std::cell::Cell::get) > 0,
      before: self.writes.take(),
    }));
  }

  /// Gives each object of `renamed`, made since `since`, the name of the one made in the same
  /// place in an earlier pass through the loop: every reference to it written since is to that
  /// one, which holds what either held and, as both may still exist, stands for several.
  pub fn rename_made(&mut self, renamed: &[(ObjId, ObjId)], since: &Heap) {
    let map: crate::hash::HashMap<ObjId, ObjId> = renamed.iter().copied().collect();
    for (made, name) in renamed {
      go_by_one(*made, *name);
    }
    let rename = |id: ObjId| map.get(&id).copied().unwrap_or(id);
    let names_one = |ty: &Ty| {
      let mut found = Vec::new();
      ty.objects(&mut found);
      found.iter().any(|object| map.contains_key(&object.id))
    };
    for id in diverged(&self.writes, &since.writes) {
      let Some(slot) = get(self.slots.as_ref(), id) else {
        continue;
      };
      let origin_renamed =
        matches!(&slot.origins, Origins::These(ids) if ids.iter().any(|id| map.contains_key(id)));
      if !names_one(&slot.ty)
        && !origin_renamed
        && !slot.group.is_some_and(|group| map.contains_key(&group))
      {
        continue;
      }
      let mut slot = (**slot).clone();
      slot.ty.rename_objects(&rename);
      slot.origins = slot.origins.renamed(id, &rename);
      slot.group = slot.group.map(rename);
      self.put(id, slot);
    }
    for (made, name) in renamed {
      let Some(new) = get(self.slots.as_ref(), *made).cloned() else {
        continue;
      };
      let joined = match get(self.slots.as_ref(), *name).cloned() {
        Some(old) => {
          let mut ty = old.ty.join(&new.ty);
          self.compact(&mut ty);
          Slot {
            ty,
            summary: true,
            written: 0,
            lost: old.lost || new.lost,
            born: old.born.max(new.born),
            declared: old.declared || new.declared,
            once_declared: old.once_declared.clone().or_else(|| new.once_declared.clone()),
            folded: old.folded || new.folded,
            closed: (!old.summary || old.closed) && (!new.summary || new.closed),
            // What the pass made has this one's number from now on.
            origins: Origins::joined(*name, [(*name, &old.origins), (*made, &new.origins)]),
            group: None,
            private: old.private && new.private,
            why: old.why.clone().or_else(|| new.why.clone()),
          }
        }
        None => Slot {
          origins: new.origins.renamed(*name, &rename),
          ..(*new).clone()
        },
      };
      // What still names it, outside this state (what the pass returned or yielded), finds
      // what the one it is now holds; and as it is folded into that one, what is written
      // through that one reaches it.
      let left = Slot {
        ty: joined.ty.clone(),
        summary: false,
        written: 0,
        lost: joined.lost,
        born: joined.born,
        declared: joined.declared,
        once_declared: joined.once_declared.clone(),
        folded: true,
        closed: false,
        origins: Origins::joined(*made, [(*name, &joined.origins)]),
        group: None,
        private: new.private,
        why: joined.why.clone(),
      };
      self.put(*name, joined);
      self.put(*made, left);
    }
  }

  /// Each of `objects` that this store has stands, from now on, for several (only for itself
  /// and what is folded into it): made in a pass through a loop, it is one of the objects made
  /// there each time round, which take its name (see [`Heap::rename_made`]).
  pub fn stand_for_several(&mut self, objects: &[ObjId]) {
    for id in objects {
      if let Some(slot) = get(self.slots.as_ref(), *id)
        && !slot.summary
      {
        let mut slot = (**slot).clone();
        slot.summary = true;
        slot.closed = true;
        self.put(*id, slot);
      }
    }
  }

  /// Whether the store has the object named `id`, and shows what it holds.
  pub fn has_live(&self, id: ObjId) -> bool {
    id >= self.dropped_before && !self.stale(id) && get(self.slots.as_ref(), id).is_some()
  }

  /// Puts a new object holding `contents` in the store and gives the reference to it.
  /// `contents` that is not an object's (an `Unknown`, say) is given back as it is.
  pub fn alloc(&mut self, contents: Ty) -> Ty {
    let Some(kind) = kind_of(&contents) else {
      return contents;
    };
    let id = fresh_id();
    note_made(ObjectRef { kind, id });
    let slot = Slot {
      ty: contents,
      summary: false,
      written: 0,
      lost: false,
      born: id,
      declared: false,
      once_declared: None,
      folded: false,
      closed: false,
      origins: Origins::Own,
      group: None,
      private: false,
      why: None,
    };
    self.put(id, slot);
    Ty::Ref(ObjectRef { kind, id })
  }

  /// [`Heap::alloc`] for an object made for one expression that only reads it, which nothing
  /// else will hold (see `Slot::private`).
  pub fn alloc_private(&mut self, contents: Ty) -> Ty {
    let reference = self.alloc(contents);
    if let Ty::Ref(object) = &reference
      && let Some(slot) = self.slot(object.id)
    {
      let mut slot = (**slot).clone();
      slot.private = true;
      self.put(object.id, slot);
    }
    reference
  }

  /// [`Heap::alloc`] for an object that stands for any of its kind: a value that came from
  /// outside the program state, whose object is not known.
  pub fn alloc_summary(&mut self, contents: Ty) -> Ty {
    let reference = self.alloc(contents);
    if let Ty::Ref(object) = &reference {
      self.mark_summary(object.id);
    }
    reference
  }

  /// The object `value` is, made where a value that stands for any of its kind was: exactly
  /// one, new, as a function documented to make a new one gives (`sorted`).
  pub fn made_now(&mut self, value: &Ty) {
    let Ty::Ref(object) = value.undeclared().0 else {
      return;
    };
    if let Some(slot) = self.slot(object.id)
      && slot.summary
      && !slot.closed
    {
      let mut slot = (**slot).clone();
      slot.summary = false;
      slot.origins = Origins::Own;
      self.put(object.id, slot);
    }
  }

  /// [`Heap::alloc`] for an object that stands for whichever object `target`, one that stands
  /// for several, is: for any of its kind, unless `target` stands only for the objects folded
  /// into one (closed), as this one then does.
  pub fn alloc_standing_for(&mut self, target: ObjectRef, contents: Ty) -> Ty {
    let origins = self
      .slot(target.id)
      .filter(|slot| slot.summary && slot.closed)
      .map(|slot| slot.origins.clone());
    let reference = self.alloc_summary(contents);
    if let Some(declared) = self.slot(target.id).and_then(|slot| slot.once_declared.clone())
      && let Ty::Ref(object) = &reference
      && let Some(slot) = self.slot(object.id)
    {
      let mut slot = (**slot).clone();
      slot.once_declared = Some(declared);
      self.put(object.id, slot);
    }
    if let Some(origins) = origins
      && let Ty::Ref(object) = &reference
      && let Some(slot) = self.slot(object.id) {
        let mut slot = (**slot).clone();
        slot.closed = true;
        slot.origins = Origins::joined(object.id, [(target.id, &origins)]);
        self.put(object.id, slot);
      }
    reference
  }

  fn mark_summary(&mut self, id: ObjId) {
    if let Some(slot) = self.slot(id) {
      let slot = Slot {
        ty: slot.ty.clone(),
        summary: true,
        written: 0,
        lost: slot.lost,
        born: slot.born,
        declared: slot.declared,
        once_declared: slot.once_declared.clone(),
        folded: slot.folded,
        closed: false,
        origins: slot.origins.clone(),
        group: slot.group,
        private: slot.private,
        why: slot.why.clone(),
      };
      self.put(id, slot);
    }
  }

  /// What the object holds, in the shape of its kind. An object the store does not have is one
  /// nothing is known about.
  pub fn contents(&self, object: ObjectRef) -> Ty {
    match self.slot(object.id) {
      // What it holds now says nothing about what it will hold then, not even of what kind.
      Some(slot) if self.stale(object.id) => match &slot.ty {
        Ty::Instance { class, name, .. } => Ty::Instance {
          class: *class,
          name: name.clone(),
          attrs: Default::default(),
          partial: true,
        },
        _ => unknown(object.kind),
      },
      Some(slot) => slot.ty.clone(),
      None => unknown(object.kind),
    }
  }

  /// What the object `ty` refers to holds, if it is a reference.
  pub fn contents_of(&self, ty: &Ty) -> Option<Ty> {
    match ty {
      Ty::Ref(object) => Some(self.contents(*object)),
      _ => None,
    }
  }

  /// `ty` itself, unless it is a reference: then what the object holds.
  /// The objects what `ty` loads as names (see [`Heap::load`]), found without copying what it
  /// holds.
  pub fn objects_loaded(&self, ty: &Ty, found: &mut Vec<ObjectRef>) {
    match ty {
      // As `contents` gives it: one shown without what it holds, or with no slot, names none.
      Ty::Ref(object) => {
        if let Some(slot) = self.slot(object.id)
          && !self.stale(object.id)
        {
          slot.ty.objects(found);
        }
      }
      Ty::Declared(inner) => self.objects_loaded(inner, found),
      Ty::View(..) => self.load(ty).objects(found),
      other => other.objects(found),
    }
  }

  pub fn load(&self, ty: &Ty) -> Ty {
    match ty {
      Ty::Ref(object) => self.contents(*object),
      Ty::Declared(inner) => self.load(inner),
      // A view is read as what the dict holds at this moment; an iterator as what what it was
      // made from holds.
      Ty::View(source, part) => Ty::Iterable(Box::new(part.read(source, &|one: &Ty| self.load(one)))),
      other => other.clone(),
    }
  }

  /// Whether what `ty` is was taken on trust from an annotation.
  pub fn is_declared(&self, ty: &Ty) -> bool {
    match ty {
      Ty::Ref(object) => self.slot(object.id).is_some_and(|slot| slot.declared),
      Ty::Declared(_) => true,
      _ => false,
    }
  }

  /// Whether `ty` is an object kept, once handed to code that is not followed, as one of the
  /// class it was of (see [`Heap::lose`]).
  pub fn kept_after_handed_on(&self, ty: &Ty) -> bool {
    match ty {
      Ty::Ref(object) => self
        .slot(object.id)
        .is_some_and(|slot| slot.lost && matches!(slot.ty, Ty::Instance { .. })),
      _ => false,
    }
  }

  /// Whether which object `ty` is was taken on trust from an annotation, whatever has been
  /// written into it since: it may be of a subclass of the class it is said to be of.
  pub fn is_of_declared_class(&self, ty: &Ty) -> bool {
    match ty {
      Ty::Ref(object) => self.is_declared(ty) || self.once_declared(*object),
      _ => self.is_declared(ty),
    }
  }

  /// Whether `object` is one only declared to be what it is, whatever has been written into it
  /// since.
  pub fn once_declared(&self, object: ObjectRef) -> bool {
    self.slot(object.id).is_some_and(|slot| slot.once_declared.is_some())
  }

  /// Whether anything in `ty`, or in the objects it reaches, was taken on trust from an
  /// annotation.
  pub fn rests_on_declared(&self, ty: &Ty) -> bool {
    fn mentions(ty: &Ty) -> bool {
      let mut ty = ty.clone();
      matches!(ty, Ty::Declared(_)) || ty.children_mut().into_iter().any(|child| mentions(child))
    }
    mentions(ty)
      || self.reachable(ty).into_iter().any(|object| {
        self
          .slot(object.id)
          .is_some_and(|slot| slot.declared || mentions(&slot.ty))
      })
  }

  /// [`Heap::attach`] for a value that an annotation says is of type `ty`.
  pub fn attach_declared(&mut self, ty: &Ty) -> Ty {
    // In the store already, as part of something larger.
    if matches!(ty, Ty::Declared(_)) {
      return ty.clone();
    }
    let mut ty = ty.clone();
    for child in ty.children_mut() {
      *child = self.attach_declared(child);
    }
    let reference = self.alloc_summary(ty);
    match &reference {
      Ty::Ref(object) => {
        if let Some(slot) = self.slot(object.id) {
          let mut slot = (**slot).clone();
          slot.declared = true;
          slot.once_declared = Some(Rc::new(slot.ty.clone()));
          self.put(object.id, slot);
        }
        reference
      }
      _ => reference.declared(),
    }
  }

  /// Whether `a` and `b`, two in the store of one kind, may be one object: one of them stands for
  /// any of its kind, or something each may be is the same (see [`Origins`]). One the store does
  /// not have may be any.
  pub fn may_be_one(&self, a: ObjectRef, b: ObjectRef) -> bool {
    let (Some(x), Some(y)) = (self.slot(a.id), self.slot(b.id)) else {
      return true;
    };
    if a.id == b.id {
      return true;
    }
    // One that stands for any of its kind is not one made after it.
    let open = |slot: &Slot| slot.summary && !slot.closed;
    let exact = |slot: &Slot| !slot.summary && !slot.folded;
    if open(x) || open(y) {
      return !(open(x) && exact(y) && y.born > x.born || open(y) && exact(x) && x.born > y.born);
    }
    // One that is exactly one, and has not been folded into another, is only itself.
    if !(x.summary || x.folded) || !(y.summary || y.folded) {
      return false;
    }
    let mut wanted = Vec::new();
    if !y.origins.collect(b.id, &mut wanted) {
      return true;
    }
    wanted.sort_unstable();
    x.origins.any_of(a.id, &wanted)
  }

  /// What names this store's state as it is: the same for two stores only where every object
  /// in them is the same (the last write each went through).
  pub fn state_mark(&self) -> usize {
    self.writes.as_ref().map_or(0, |write| Rc::as_ptr(write) as usize)
  }

  /// Whether the object is held by one value alone, which no other value may be (see
  /// `Slot::private`): a function's `__dict__`, or a copy made for one read.
  pub fn is_private(&self, object: ObjectRef) -> bool {
    self.slot(object.id).is_some_and(|slot| slot.private)
  }

  /// Whether the object stands for any of its kind rather than exactly one. One the store
  /// does not have does.
  pub fn is_summary(&self, object: ObjectRef) -> bool {
    self.slot(object.id).is_none_or(|slot| slot.summary)
  }

  /// Makes `objects` a group of *alternatives*: objects of which, on any path, at most one
  /// exists, as one call of what may be any of several classes makes one object of one of
  /// them. A value that may be any of a group is therefore, on each path, exactly the one
  /// that exists there; what holds of the group follows from that:
  ///
  /// - a write through such a value is made to each as a write to exactly that object;
  /// - a call of methods of the value is a call on each from the same state, and after it each
  ///   object holds what the call on it left (the others were not there);
  /// - a method they each have from the same definition runs once, for whichever it is.
  ///
  /// An object folded into one that stands for several is no longer exactly one, and so is no
  /// longer an alternative.
  pub fn make_alternatives(&mut self, objects: &[ObjId]) {
    let Some(first) = objects.first().copied() else {
      return;
    };
    for id in objects {
      if let Some(slot) = self.slot(*id) {
        let mut slot = (**slot).clone();
        slot.group = Some(first);
        self.put(*id, slot);
      }
    }
  }

  /// The group of alternatives the object is one of, if it is exactly one object.
  pub fn group_of(&self, object: ObjectRef) -> Option<ObjId> {
    self
      .slot(object.id)
      .filter(|slot| !slot.summary)
      .and_then(|slot| slot.group)
  }

  /// The group of alternatives that `members` all are, each a different one of it; `None` if
  /// they are not (see [`Heap::make_alternatives`]).
  pub fn alternatives_of(&self, members: &[Ty]) -> Option<ObjId> {
    let mut group = None;
    let mut seen = Vec::new();
    for member in members {
      let Ty::Ref(object) = member else {
        return None;
      };
      let of = self.group_of(*object)?;
      if group.is_some_and(|group| group != of) || seen.contains(&object.id) {
        return None;
      }
      group = Some(of);
      seen.push(object.id);
    }
    group.filter(|_| seen.len() >= 2)
  }

  /// Whether object `id` is in the store and holds nothing known: given up on, held by
  /// something not followed, or allowed to hold anything. Not a read of it (see
  /// [`start_recording`]).
  pub fn holds_nothing_known(&self, id: ObjId) -> bool {
    if id < self.dropped_before {
      return true;
    }
    get(self.slots.as_ref(), id).is_some_and(|slot| slot.lost || admits_anything(&slot.ty))
  }

  /// What instance `id` holds, as the store has it now: its class, and the attributes it
  /// holds nothing known of. `None` for an object that is not an instance with attributes in
  /// the store, or that nothing is known of. Not a read of it.
  pub fn instance_unknowns(&self, id: ObjId) -> Option<(crate::ty::ClassId, Vec<String>)> {
    if id < self.dropped_before {
      return None;
    }
    let slot = get(self.slots.as_ref(), id)?;
    if slot.lost {
      return None;
    }
    let Ty::Instance { class, attrs, .. } = &slot.ty else {
      return None;
    };
    let unknown = attrs
      .iter()
      .filter(|(_, value)| holds_anything(value))
      .map(|(name, _)| name.clone())
      .collect();
    Some((*class, unknown))
  }

  /// Each attribute instance `id` holds, as the store has it now. Not a read of it.
  pub fn each_instance_attr(&self, id: ObjId, mut each: impl FnMut(&str, &Ty)) {
    if id < self.dropped_before {
      return;
    }
    if let Some(slot) = get(self.slots.as_ref(), id)
      && let Ty::Instance { attrs, .. } = &slot.ty
    {
      attrs.iter().for_each(|(name, value)| each(name, value));
    }
  }

  /// What instance `id` holds under `attr`, as the store has it now: `None` where it is not
  /// an instance in the store, or holds nothing there. Not a read of it.
  pub fn instance_attr(&self, id: ObjId, attr: &str) -> Option<&Ty> {
    if id < self.dropped_before {
      return None;
    }
    let slot = get(self.slots.as_ref(), id)?;
    match &slot.ty {
      Ty::Instance { attrs, .. } if !slot.lost => attrs.get(attr),
      _ => None,
    }
  }

  /// Whether object `id` is in the store and something is known of what it holds: neither
  /// given up on nor allowed to hold anything. Not a read of it.
  pub fn knows_something_of(&self, id: ObjId) -> bool {
    id >= self.dropped_before
      && get(self.slots.as_ref(), id).is_some_and(|slot| !slot.lost && !admits_anything(&slot.ty))
  }

  /// Whether something not followed holds the object already, or it was given up on for good:
  /// nothing more can be said of it.
  pub fn is_lost(&self, object: ObjectRef) -> bool {
    self.slot(object.id).is_none_or(|slot| slot.lost)
  }

  /// Replaces what the object holds.
  pub fn store(&mut self, object: ObjectRef, contents: Ty) {
    let Some(slot) = self.slot(object.id) else {
      return;
    };
    if slot.lost || admits_anything(&slot.ty) {
      note_wrote_unknown(object.id);
    }
    if slot.lost {
      return;
    }
    // Something given up on now says why, when the run explains that.
    let why = (explaining() && admits_anything(&contents))
      .then(given_up)
      .flatten();
    let slot = Slot {
      ty: contents,
      summary: slot.summary,
      written: 0,
      born: slot.born,
      lost: false,
      declared: false,
      once_declared: slot.once_declared.clone(),
      folded: slot.folded,
      closed: slot.closed,
      origins: slot.origins.clone(),
      group: slot.group,
      private: slot.private,
      why,
    };
    self.put(object.id, slot);
  }

  /// [`Heap::store`], where `contents` is what a test says of what the object was declared to hold:
  /// still on trust.
  pub fn say_declared(&mut self, object: ObjectRef, contents: Ty) {
    if let Some(slot) = self.slot(object.id) {
      let mut slot = (**slot).clone();
      slot.ty = contents;
      self.put(object.id, slot);
    }
  }

  /// Gives up on what the object holds for good: it is held by something that is not
  /// followed, so whatever is learned about it later may already be out of date.
  pub fn lose(&mut self, object: ObjectRef) {
    let Some(slot) = self.slot(object.id) else {
      return;
    };
    // All that is said about a declared object is what it is declared to be, which holds
    // whoever has it.
    if slot.declared {
      return;
    }
    // One written to since: it is what it was declared to be again.
    if slot.once_declared.is_some() {
      self.declared_again(object);
      return;
    }
    // Code not followed may change what an instance holds, but not, short of assigning
    // `__class__` (data model 3.3.1), which class it is of: it is taken to be of it still,
    // holding what is not known, unless the project assigns `__class__` somewhere.
    let kept = match &slot.ty {
      Ty::Instance { class, name, .. } if !CLASSES_MAY_CHANGE.with(|may| may.get()) => Some(Ty::Instance {
        class: *class,
        name: name.clone(),
        attrs: Default::default(),
        partial: true,
      }),
      _ => None,
    };
    let slot = Slot {
      ty: kept.clone().unwrap_or_else(|| unknown(object.kind)),
      summary: slot.summary,
      written: 0,
      born: slot.born,
      lost: true,
      declared: slot.declared,
      once_declared: slot.once_declared.clone(),
      folded: slot.folded,
      closed: slot.closed,
      origins: slot.origins.clone(),
      group: slot.group,
      private: slot.private,
      why: given_up(),
    };
    self.put(object.id, slot);
  }

  /// Whether each of these objects is as it is in `other`, a state this one came from or that
  /// came from the same one.
  /// What the objects `ids` hold in this store, kept to be compared with a later store (see
  /// [`Heap::holds_as`]): only those, not the whole store, whose being kept would make each
  /// later change to it copy what it changes.
  pub fn snapshot(&self, ids: &[ObjId]) -> Snapshot {
    Snapshot {
      slots: ids.iter().map(|id| (*id, self.slot(*id).cloned())).collect(),
      dropped_before: self.dropped_before,
      stale_before: self.stale_before,
    }
  }

  /// Whether the objects `snapshot` was taken of hold now what they held then: the same slot,
  /// or an equal one.
  pub fn holds_as(&self, snapshot: &Snapshot) -> bool {
    self.dropped_before == snapshot.dropped_before
      && self.stale_before == snapshot.stale_before
      && snapshot
        .slots
        .iter()
        .all(|(id, then)| match (self.slot(*id), then) {
          (Some(now), Some(then)) => Rc::ptr_eq(now, then) || now == then,
          (None, None) => true,
          _ => false,
        })
  }

  /// Where a statement may have been left part way, by an exception a handler catches (8.4):
  /// each object stored to while it ran, in `held`, holds what it held at some moment of it, on
  /// any path, before one of those stores or after. Each store is done whole or not at all. An
  /// object made on a path that raised, which this state does not have, is brought in where
  /// something here, or in `roots`, may now name it.
  pub fn widen_to_held(&mut self, held: &HeldStores, roots: &[Ty]) {
    let mut stores: Vec<&Store> = held.stores.iter().collect();
    stores.sort_by_key(|(id, ..)| *id);
    let moments = |id: ObjId| {
      let from = stores.partition_point(|(other, ..)| *other < id);
      stores[from..].iter().take_while(move |(other, ..)| *other == id)
    };
    let mut named = Vec::new();
    for root in roots {
      root.objects(&mut named);
    }
    for at_once in stores.chunk_by(|a, b| a.0 == b.0) {
      let id = at_once[0].0;
      let Some(now) = self.slot(id).cloned() else {
        continue;
      };
      if let Some(slot) = Self::at_any_moment(id, Some(&now), at_once.iter().copied()) {
        slot.ty.objects(&mut named);
        self.put_widened(id, slot);
      }
    }
    while let Some(object) = named.pop() {
      if object.id < self.dropped_before || self.slot(object.id).is_some() {
        continue;
      }
      if let Some(slot) = Self::at_any_moment(object.id, None, moments(object.id).copied()) {
        slot.ty.objects(&mut named);
        self.put_widened(object.id, slot);
      }
    }
    for id in &held.given_up {
      if let Some(kind) = self.slot(*id).map(|slot| kind_of(&slot.ty).unwrap_or(ObjectKind::Instance(0))) {
        self.forget(ObjectRef { kind, id: *id });
      }
    }
  }

  fn put_widened(&mut self, id: ObjId, mut slot: Slot) {
    self.compact(&mut slot.ty);
    self.put(id, slot);
  }

  /// What object `id`, holding `now`, held at any moment of `stores`, if that is more.
  fn at_any_moment<'a>(
    id: ObjId,
    now: Option<&Rc<Slot>>,
    stores: impl Iterator<Item = &'a Store>,
  ) -> Option<Slot> {
    let mut joined: Option<Slot> = None;
    let mut last = now;
    for moment in stores.flat_map(|(_, before, after)| before.iter().chain([after])) {
      if last.is_some_and(|last| Rc::ptr_eq(last, moment)) || now.is_some_and(|now| Rc::ptr_eq(now, moment)) {
        continue;
      }
      last = Some(moment);
      let so_far = joined.as_ref().or(now.map(|now| &**now));
      joined = Some(match so_far {
        Some(so_far) => joined_slot(id, so_far, moment),
        None => (**moment).clone(),
      });
    }
    joined.filter(|joined| now.is_none_or(|now| *joined != **now))
  }

  /// What an object once declared to be what it is holds where it may have been changed in a way
  /// not seen: what it was declared to hold, and what was written into it since, on trust, as
  /// what was declared is. What is written into it after is followed again.
  fn declared_again(&mut self, object: ObjectRef) {
    let Some(slot) = self.slot(object.id) else {
      return;
    };
    let Some(declared) = slot.once_declared.clone() else {
      return;
    };
    let mut slot = (**slot).clone();
    slot.ty = match ((*declared).clone(), &slot.ty) {
      (Ty::Instance { class, name, mut attrs, partial }, Ty::Instance { attrs: written, .. }) => {
        for (attr, held) in written.iter() {
          attrs.insert(attr.clone(), held.clone());
        }
        Ty::Instance { class, name, attrs, partial }
      }
      (declared, _) => declared,
    };
    slot.declared = true;
    slot.written = 0;
    self.put(object.id, slot);
  }

  /// Gives up on what the object holds now: it may have been changed in a way not seen. A
  /// collection may hold anything, what it held among it: that is not forgotten, so what is
  /// done to an item taken out of it is done to each it may be (see `Ty::lost`).
  pub fn forget(&mut self, object: ObjectRef) {
    let Some(slot) = self.slot(object.id) else {
      return;
    };
    // Code not followed changes no table that nothing changes.
    if slot.settled() || self.keeps_whole(object.id) {
      return;
    }
    if slot.once_declared.is_some() {
      self.declared_again(object);
      return;
    }
    let given_up = slot.ty.holding_anything(None).unwrap_or_else(|| unknown(object.kind));
    FORGOTTEN.with(|count| count.set(count.get() + 1));
    self.store(object, given_up);
  }

  /// [`Heap::forget`], of a collection that may have become `contents`: it may hold what that
  /// holds, too.
  pub fn may_have_become(&mut self, object: ObjectRef, contents: &Ty) {
    let Some(slot) = self.slot(object.id) else {
      return;
    };
    // Most often it may hold anything already, what `contents` names among it.
    let is = |held: &Ty, one: &Ty| match (held, one) {
      (Ty::Ref(held), Ty::Ref(one)) => self.still_names(*held, *one),
      (held, one) => held == one,
    };
    if slot.declared
      || slot.lost
      || (admits_anything(&slot.ty) && slot.ty.names_all_in(contents, &is))
    {
      return;
    }
    match slot.ty.holding_anything(Some(contents)) {
      // Folded, as a join is: objects that loops make would be named without end.
      Some(mut either) => {
        self.compact(&mut either);
        if self.slot(object.id).is_some_and(|slot| slot.ty != either) {
          self.store(object, either);
        }
      }
      None => self.forget(object),
    }
  }

  /// Between two programs (9.1): puts back each object written since `start`, a state this one
  /// came from, as it was at the first of `marks` after it was made, from `at_marks`, the store
  /// at each mark. Each mark is a moment since `start`, in order, at which the objects that
  /// existed were as importing the modules run so far left them. What the body of a module
  /// being imported wrote since is done again where a later program imports that module, which
  /// is not run again (see [`Heap::redo`]); one whose state then is not kept is given up on.
  /// What was put back that only the program's own code wrote.
  pub fn put_back_changes(
    &mut self,
    start: &Heap,
    marks: &[Mark],
    at_marks: &[Heap],
  ) -> Vec<ObjectRef> {
    let mut put_back = Vec::new();
    // For each object written: whether a module being imported wrote it, and when.
    let mut written: crate::hash::HashMap<ObjId, Vec<(u64, bool)>> = Default::default();
    let (mut ours, mut theirs) = (self.writes.as_ref(), start.writes.as_ref());
    loop {
      match (ours, theirs) {
        (None, None) => break,
        (Some(x), Some(y)) if Rc::ptr_eq(x, y) => break,
        (Some(x), Some(y)) if x.depth < y.depth => theirs = y.before.as_ref(),
        (Some(x), _) => {
          written.entry(x.id).or_default().push((x.number, x.importing));
          ours = x.before.as_ref();
        }
        (None, Some(y)) => theirs = y.before.as_ref(),
      }
    }
    for (id, writes) in written {
      let Some(index) = marks.iter().position(|mark| id < mark.next_object) else {
        continue;
      };
      let since = marks[index].next_write;
      let after: Vec<bool> = writes
        .iter()
        .filter(|(number, _)| *number >= since)
        .map(|(_, importing)| *importing)
        .collect();
      if after.is_empty() {
        continue;
      }
      let kept = at_marks.get(index).and_then(|then| then.slot(id)).cloned();
      match kept {
        Some(slot) if id >= self.dropped_before => {
          let kind = kind_of(&slot.ty).unwrap_or(ObjectKind::Instance(0));
          insert(&mut self.slots, id, 0, slot);
          if !after.contains(&true) {
            put_back.push(ObjectRef { kind, id });
          }
        }
        _ => {
          let Some(slot) = self.slot(id) else {
            continue;
          };
          let kind = kind_of(&slot.ty).unwrap_or(ObjectKind::Instance(0));
          self.forget(ObjectRef { kind, id });
        }
      }
    }
  put_back
  }

  /// The objects that existed at `mark` that have been written since, in this heap, which was
  /// `start` then.
  pub fn changed_objects_since(&self, start: &Heap, mark: Mark) -> Vec<ObjectRef> {
    diverged(&self.writes, &start.writes)
      .into_iter()
      .filter(|id| *id < mark.next_object)
      .filter_map(|id| {
        let slot = self.slot(id)?;
        (slot.written >= mark.next_write).then(|| ObjectRef {
          kind: kind_of(&slot.ty).unwrap_or(ObjectKind::Instance(0)),
          id,
        })
      })
      .collect()
  }

  /// Whether an object that existed at `mark` has been written since, in this heap, which was
  /// `start` then.
  pub fn changed_since(&self, start: &Heap, mark: Mark) -> bool {
    diverged(&self.writes, &start.writes).into_iter().any(|id| {
      id < mark.next_object
        && self
          .slot(id)
          .is_none_or(|slot| slot.written >= mark.next_write)
    })
  }

  /// Gives up on every object there is. One created from here on is known as usual.
  pub fn forget_all(&mut self) {
    note_forgetting();
    self.dropped_before = NEXT_OBJECT.load(Ordering::Relaxed);
    self.slots = None;
    self.dropped_why = given_up();
  }

  /// From here on, every object that exists now is shown without what it holds: for
  /// inferring a function body, which runs later, when the objects around it may hold
  /// something else.
  /// `kept_whole` are shown with what they hold all the same: nothing in the program can
  /// change them.
  pub fn forget_values(&mut self, kept_whole: &[ObjId]) {
    note_forgetting();
    self.stale_before = NEXT_OBJECT.load(Ordering::Relaxed);
    self.kept_whole = (!kept_whole.is_empty()).then(|| kept_whole.into());
  }

  /// What `objects` hold may have been changed by code not followed, though they are the objects they
  /// were: from here on each may hold anything of its kind.
  pub fn may_have_changed(&mut self, objects: impl IntoIterator<Item = ObjectRef>) {
    for object in objects {
      let contents = match self.contents(object) {
        Ty::Instance { class, name, .. } => Ty::Instance {
          class,
          name,
          attrs: Default::default(),
          partial: true,
        },
        _ => unknown(object.kind),
      };
      if self.contents(object) != contents {
        self.store(object, contents);
      }
    }
  }

  /// Whether the object named `id` is shown without what it holds.
  fn stale(&self, id: ObjId) -> bool {
    id < self.stale_before && !self.keeps_whole(id)
  }

  /// Whether nothing in the program can change the object named `id` (see [`Heap::forget_values`]).
  pub fn keeps_whole(&self, id: ObjId) -> bool {
    self.kept_whole.as_ref().is_some_and(|kept| kept.contains(&id))
  }

  /// Whether the object is shown without what it holds (see [`Heap::forget_values`]): also
  /// without what is put in it from here on, which can then be reached unseen through it.
  pub fn hides_values(&self, object: ObjectRef) -> bool {
    self.stale(object.id)
  }

  /// The objects that may be `target` (see [`Heap::may_be_one`]), itself first: what a write to
  /// it, or to what may be it, may change.
  pub fn may_be(&self, target: ObjectRef) -> Vec<ObjectRef> {
    let mut found = vec![target];
    let others = self.may_be_any_of(target.kind, &[target], Among::All);
    found.extend(others.into_iter().filter(|other| other.id != target.id));
    found
  }

  /// The objects folded into `object`, one of which it is; `None` where they are too many to say.
  /// Empty for one that nothing was folded into.
  pub fn stands_for(&self, object: ObjectRef) -> Option<Vec<ObjId>> {
    let mut ids = Vec::new();
    let known = match self.slot(object.id) {
      Some(slot) if slot.summary => slot.origins.collect(object.id, &mut ids),
      _ => true,
    };
    ids.retain(|id| *id != object.id);
    known.then_some(ids)
  }

  /// The objects of `kind` that may be one of `targets`, which are of that kind, besides the
  /// targets that are exactly one object.
  fn may_be_any_of(&self, kind: ObjectKind, targets: &[ObjectRef], among: Among) -> Vec<ObjectRef> {
    let mut ids = Vec::new();
    let mut many = false;
    // Only what stands for any of the kind may be one that has not been folded.
    let mut apart = true;
    for target in targets {
      let Some(slot) = self.slot(target.id) else {
        return self.objects_which(kind, Which::All, among);
      };
      if slot.summary && !slot.closed {
        return self.made_by(kind, targets, among);
      }
      apart &= !slot.summary && !slot.folded;
      many |= !slot.origins.collect(target.id, &mut ids);
    }
    if apart {
      return self.objects_which(kind, Which::OpenSummaries, among);
    }
    if many {
      return self.objects_which(kind, Which::Shared, among);
    }
    ids.sort_unstable();
    ids.dedup();
    self.objects_which(kind, Which::AnyOf(ids.into()), among)
  }

  /// The objects of `kind` that may be one of `targets`, as [`Heap::may_be`] says, for which
  /// [`Heap::forget`] would do something.
  pub fn to_forget_with(&self, kind: ObjectKind, targets: &[ObjectRef]) -> Vec<ObjectRef> {
    self.may_be_any_of(kind, targets, Among::Unsettled)
  }

  /// The objects of `kind` that any of `targets`, one of which stands for any of its kind, may
  /// be: each but one made after every target that is exactly one object (3.1), which is
  /// only itself.
  fn made_by(&self, kind: ObjectKind, targets: &[ObjectRef], among: Among) -> Vec<ObjectRef> {
    let latest = targets
      .iter()
      .map(|target| self.slot(target.id).map_or(ObjId::MAX, |slot| slot.born))
      .max()
      .unwrap_or(ObjId::MAX);
    let mut found = self.objects_which(kind, Which::All, among);
    found.retain(|object| {
      self
        .slot(object.id)
        .is_none_or(|slot| slot.summary || slot.folded || slot.born <= latest)
    });
    found
  }

  fn objects_which(&self, kind: ObjectKind, which: Which, among: Among) -> Vec<ObjectRef> {
    let found = self.objects_which_now(kind, &which, among);
    if RECORDING.with(|depth| depth.get() > 0) {
      let ids = found.iter().map(|object| object.id).collect();
      QUERY_LOG.with(|log| log.borrow_mut().push(Query { kind, which, among, found: ids }));
    }
    found
  }

  /// [`Heap::objects_which`], not recorded.
  fn objects_which_now(&self, kind: ObjectKind, which: &Which, among: Among) -> Vec<ObjectRef> {
    struct Walk<'a> {
      kind: ObjectKind,
      /// The [`kind_code`] of `kind`.
      code: Option<u32>,
      which: &'a Which,
      among: Among,
      /// The [`Branch::origins`] of the objects sought, if only some are.
      origins: Option<u64>,
      dropped_before: ObjId,
      found: Vec<ObjectRef>,
    }
    impl Walk<'_> {
      fn visit(&mut self, node: &Node, id: ObjId, level: u32, wanted: u64) {
        match node {
          Node::Leaf(slot, meta) => {
            // What the slot's flags and kind say is read from `meta`, not the slot, which is
            // only read where that does not say (see `Meta`).
            let meta = *meta;
            if id < self.dropped_before || meta.has(Meta::PRIVATE) {
              return;
            }
            if self.among == Among::Unsettled && meta.has(Meta::SETTLED) {
              return;
            }
            let summary = meta.has(Meta::SUMMARY);
            let open = summary && !meta.has(Meta::CLOSED);
            let shared = summary || meta.has(Meta::FOLDED);
            let maybe = match &self.which {
              Which::All => true,
              Which::OpenSummaries => open,
              Which::Shared | Which::AnyOf(_) => shared,
            };
            if !maybe {
              return;
            }
            let of_kind = meta.is_kind(slot, self.kind, self.code)
              // An instance given up on no longer says what class it is.
              || (meta.has(Meta::EXTERNAL) && matches!(self.kind, ObjectKind::Instance(_)));
            let matches = of_kind
              && match &self.which {
                Which::AnyOf(ids) => open || slot.origins.any_of(id, ids),
                _ => true,
              };
            if matches {
              self.found.push(ObjectRef {
                kind: self.kind,
                id,
              });
            }
          }
          Node::Branch(branch) => {
            let has = match self.which {
              Which::All => branch.kinds,
              // Each finds only objects that stand for several or were folded into one.
              Which::Shared | Which::AnyOf(_) => branch.shared_kinds,
              Which::OpenSummaries => branch.open_summary_kinds,
            };
            if self.among == Among::Unsettled && branch.unsettled_kinds & wanted == 0 {
              return;
            }
            let elsewhere = |origins| branch.origins & origins == 0;
            if has & wanted == 0 || self.origins.is_some_and(elsewhere) {
              return;
            }
            let shift = BITS * (LEVELS - 1 - level);
            for (index, child) in branch.children.iter().enumerate() {
              let Some(child) = child else {
                continue;
              };
              let id = id | ((index as ObjId) << shift);
              // Every object under it was dropped.
              if (id | ((1 << shift) - 1)) < self.dropped_before {
                continue;
              }
              self.visit(child, id, level + 1, wanted);
            }
          }
        }
      }
    }
    let mut walk = Walk {
      kind,
      code: kind_code(Some(kind)),
      which,
      among,
      origins: match which {
        Which::AnyOf(ids) => ids.iter().map(|id| bits_of_name(*id)).reduce(|a, b| a | b),
        _ => None,
      },
      dropped_before: self.dropped_before,
      found: Vec::new(),
    };
    let mut wanted = kind_bit(kind);
    if matches!(kind, ObjectKind::Instance(_)) {
      wanted |= UNKNOWN_BIT;
    }
    if let Some(root) = &self.slots {
      walk.visit(root, 0, 0, wanted);
    }
    walk.found
  }

  /// Every object `ty` refers to, directly or through what those objects hold.
  pub fn reachable(&self, ty: &Ty) -> Vec<ObjectRef> {
    self.reachable_all(std::slice::from_ref(ty))
  }

  /// [`Heap::reachable`] from any of `values`, as from a tuple of them.
  pub fn reachable_all(&self, values: &[Ty]) -> Vec<ObjectRef> {
    let mut found: Vec<ObjectRef> = Vec::new();
    let mut pending = Vec::new();
    values.iter().for_each(|ty| ty.objects(&mut pending));
    while let Some(object) = pending.pop() {
      if found.iter().any(|seen| seen.id == object.id) {
        continue;
      }
      found.push(object);
      if let Some(slot) = self.slot(object.id) {
        slot.ty.objects(&mut pending);
      }
    }
    found
  }

  /// The objects any of `values` reaches, through any object, that are shown with what they hold (see
  /// [`Heap::forget_values`]).
  pub fn reached_whole(&self, values: &[Ty]) -> HashMap<ObjId, ObjectRef> {
    let (mut found, mut seen) = (HashMap::default(), HashSet::default());
    let mut pending = Vec::new();
    values.iter().for_each(|ty| ty.objects(&mut pending));
    while let Some(object) = pending.pop() {
      if !seen.insert(object.id) {
        continue;
      }
      if !self.stale(object.id) {
        found.insert(object.id, object);
      }
      if let Some(slot) = self.slot(object.id) {
        slot.ty.objects(&mut pending);
      }
    }
    found
  }

  /// Every function `ty` refers to, directly or through the objects it reaches.
  pub fn functions(&self, ty: &Ty) -> Vec<crate::ty::FuncId> {
    self.functions_all(std::slice::from_ref(ty))
  }

  /// [`Heap::functions`] of any of `values`, as of a tuple of them.
  pub fn functions_all(&self, values: &[Ty]) -> Vec<crate::ty::FuncId> {
    let mut found = Vec::new();
    values.iter().for_each(|ty| ty.functions(&mut found));
    for object in self.reachable_all(values) {
      if let Some(slot) = self.slot(object.id) {
        slot.ty.functions(&mut found);
      }
    }
    found.sort_unstable();
    found.dedup();
    found
  }

  /// Every class in any of `values`, or in a collection among them: what code handed them is
  /// handed. Not one that is reached only as an attribute of an object of the project.
  pub fn classes_all(&self, values: &[Ty]) -> Vec<crate::ty::ClassId> {
    let mut found = Vec::new();
    let mut seen: Vec<ObjectRef> = Vec::new();
    let mut pending = Vec::new();
    for ty in values {
      ty.classes(&mut found);
      ty.held_objects(&mut pending);
    }
    while let Some(object) = pending.pop() {
      if matches!(object.kind, ObjectKind::Instance(_)) || seen.iter().any(|seen| seen.id == object.id) {
        continue;
      }
      seen.push(object);
      if let Some(slot) = self.slot(object.id) {
        slot.ty.classes(&mut found);
        slot.ty.held_objects(&mut pending);
      }
    }
    found.sort_unstable();
    found.dedup();
    found
  }

  /// Every module namespace in any of `values`, or held by an object they reach.
  pub fn namespaces_all(&self, values: &[Ty]) -> Vec<String> {
    let mut found = Vec::new();
    values.iter().for_each(|ty| ty.namespaces(&mut found));
    for object in self.reachable_all(values) {
      if let Some(slot) = self.slot(object.id) {
        slot.ty.namespaces(&mut found);
      }
    }
    found.sort_unstable();
    found.dedup();
    found
  }

  /// Whether any object in the store written at or after write `since` (see [`next_write`])
  /// refers to object `target`: the search stops at the first.
  pub fn refers_since(&self, since: u64, target: ObjId) -> bool {
    fn visit(node: &Node, since: u64, target: ObjId, found: &mut Vec<ObjectRef>) -> bool {
      match node {
        Node::Leaf(slot, _) => {
          if slot.written < since {
            return false;
          }
          found.clear();
          slot.ty.objects(found);
          found.iter().any(|object| object.id == target)
        }
        Node::Branch(branch) => {
          branch.latest >= since
            && branch
              .children
              .iter()
              .flatten()
              .any(|child| visit(child, since, target, found))
        }
      }
    }
    self
      .slots
      .as_ref()
      .is_some_and(|root| visit(root, since, target, &mut Vec::new()))
  }

  /// Whether any object in the store written at or after write `since` (see [`next_write`])
  /// holds a function `wanted` says yes to: the search stops at the first. What was written
  /// before holds only what existed then.
  pub fn holds_function_since(&self, since: u64, wanted: &dyn Fn(crate::ty::FuncId) -> bool) -> bool {
    fn visit(
      node: &Node,
      since: u64,
      found: &mut Vec<crate::ty::FuncId>,
      wanted: &dyn Fn(crate::ty::FuncId) -> bool,
    ) -> bool {
      match node {
        Node::Leaf(slot, _) => {
          if slot.written < since {
            return false;
          }
          found.clear();
          slot.ty.functions(found);
          found.iter().any(|id| wanted(*id))
        }
        Node::Branch(branch) => {
          branch.latest >= since
            && branch
              .children
              .iter()
              .flatten()
              .any(|child| visit(child, since, found, wanted))
        }
      }
    }
    self
      .slots
      .as_ref()
      .is_some_and(|root| visit(root, since, &mut Vec::new(), wanted))
  }

  /// Joins the store of another path into this one. Returns what objects held that the joined
  /// object no longer names (because the other path knew nothing about it): those are still
  /// held, but by something that no longer says so.
  pub fn merge(&mut self, other: &Heap) -> Vec<Ty> {
    let ids = diverged(&self.writes, &other.writes);
    // Why they were dropped is why on the path that dropped more.
    if other.dropped_before > self.dropped_before {
      self.dropped_why = other.dropped_why.clone();
    }
    self.dropped_before = self.dropped_before.max(other.dropped_before);
    if other.stale_before > self.stale_before {
      self.kept_whole = other.kept_whole.clone();
    }
    self.stale_before = self.stale_before.max(other.stale_before);
    let mut lost = Vec::new();
    let mut joined = Vec::new();
    for id in ids {
      match (self.slot(id).cloned(), other.slot(id).cloned()) {
        (Some(a), Some(b)) if Rc::ptr_eq(&a, &b) || a == b => {}
        (Some(a), Some(b)) => {
          let slot = joined_slot(id, &a, &b);
          if self.loses(&[&a.ty, &b.ty], &slot.ty) {
            lost.push(a.ty.clone());
            lost.push(b.ty.clone());
          }
          self.put(id, slot);
          joined.push(id);
        }
        // Created on the other path only.
        (None, Some(b)) => self.put(id, (*b).clone()),
        (_, None) => {}
      }
    }
    for id in joined {
      self.compact_slot(id);
    }
    lost
  }

  /// Whether `after` no longer names an object that one of `before` held. An object folded into
  /// one that stands for any of its kind is still named.
  pub fn loses(&self, before: &[&Ty], after: &Ty) -> bool {
    // Asked for every slot two paths join, so the lists are kept from one time to the next.
    thread_local! {
      static LISTS: std::cell::RefCell<(Vec<ObjectRef>, Vec<ObjectRef>)> =
        const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
    }
    LISTS.with(|lists| {
      let Ok(mut lists) = lists.try_borrow_mut() else {
        return self.loses_into(before, after, &mut Vec::new(), &mut Vec::new());
      };
      let (named, kept) = &mut *lists;
      named.clear();
      kept.clear();
      self.loses_into(before, after, named, kept)
    })
  }

  /// [`Heap::loses`], with lists to collect the objects in.
  fn loses_into(
    &self,
    before: &[&Ty],
    after: &Ty,
    named: &mut Vec<ObjectRef>,
    kept: &mut Vec<ObjectRef>,
  ) -> bool {
    // A function's `__dict__` is reached through the function alone: a join that no longer
    // says which run of a `def` made it holds nothing less (see `Ty::held_objects`).
    for ty in before {
      ty.held_objects(named);
    }
    if named.is_empty() {
      return false;
    }
    after.held_objects(kept);
    named.iter().any(|object| !kept.iter().any(|kept| self.still_names(*kept, *object)))
  }

  /// Whether what names `kept` names `object` too: it is that one, or stands for several that it
  /// may be one of.
  pub fn still_names(&self, kept: ObjectRef, object: ObjectRef) -> bool {
    kept.id == object.id
      || (kept.kind == object.kind && self.is_summary(kept) && self.may_be_one(kept, object))
  }

  /// Folds the references in `ty` that could be told apart only by which object they are:
  /// where a value may be either of two objects of one kind, it becomes one object that stands
  /// for any of that kind and holds what either may. Without this a loop that makes an object
  /// each time round would make a longer union each time round.
  pub fn compact(&mut self, ty: &mut Ty) {
    self.compact_at(ty, &mut Folding::default());
  }

  /// [`Heap::compact`], of something inside it.
  fn compact_at(&mut self, ty: &mut Ty, folding: &mut Folding) {
    // Nothing in it to fold: it stays as it is, and is not gone through.
    if !ty.has_objects_to_fold() {
      return;
    }
    // The keys of a dict followed by which object each is are told apart by just that; there
    // are only so many of them.
    let keep_keys = ty.keyed_by_objects();
    for (at, child) in ty.children_mut().into_iter().enumerate() {
      if keep_keys && at == 0 {
        continue;
      }
      self.compact_at(child, folding);
    }
    let Ty::Union(members) = ty else {
      return;
    };
    let mut groups: Vec<(ObjectKind, Vec<ObjectRef>)> = Vec::new();
    for member in members.iter() {
      if let Ty::Ref(object) = member {
        match groups.iter_mut().find(|(kind, _)| *kind == object.kind) {
          Some((_, group)) => group.push(*object),
          None => groups.push((object.kind, vec![*object])),
        }
      }
    }
    if groups.iter().all(|(_, group)| group.len() < 2) {
      return;
    }
    let mut kept: Vec<Ty> = Vec::new();
    for member in std::mem::take(members) {
      let Ty::Ref(object) = member else {
        kept.push(member);
        continue;
      };
      let Some(at) = groups.iter().position(|(kind, _)| *kind == object.kind) else {
        // Its group is already folded.
        continue;
      };
      let (kind, group) = groups.remove(at);
      let folded = match group.as_slice() {
        [only] => *only,
        group => self.fold(kind, group, folding),
      };
      kept.push(Ty::Ref(folded));
    }
    *ty = Ty::union(kept);
  }

  /// One object standing for every object in `group`: one of them that already stands for any
  /// of its kind, or else a new one.
  fn fold(
    &mut self,
    kind: ObjectKind,
    group: &[ObjectRef],
    folding: &mut Folding,
  ) -> ObjectRef {
    let ids: Vec<ObjId> = group.iter().map(|object| object.id).collect();
    let underway = folding
      .underway
      .iter()
      .find(|(members, into)| ids.iter().all(|id| id == into || members.contains(id)));
    if let Some((_, into)) = underway {
      return ObjectRef { kind, id: *into };
    }
    if let Some(into) = folding.done(&ids, self) {
      return ObjectRef { kind, id: into };
    }
    let existing = group
      .iter()
      .filter(|object| self.slot(object.id).is_some_and(|slot| slot.summary))
      .map(|object| object.id)
      .min();
    let mut contents: Option<Ty> = None;
    for object in group {
      let held = self.contents(*object);
      contents = Some(match contents {
        Some(contents) => contents.join(&held),
        None => held,
      });
    }
    let mut contents = contents.unwrap_or(Ty::External);
    // A new one is made where the join is, as an object is made where its expression is: in
    // a loop, the pass after makes it again, and it takes this one's name.
    let id = existing.unwrap_or_else(|| {
      let id = fresh_id();
      note_made(ObjectRef { kind, id });
      id
    });
    if folding.underway.len() >= MAX_FOLD_DEPTH {
      contents = unknown(kind);
    } else {
      folding.underway.push((ids, id));
      self.compact_at(&mut contents, folding);
      folding.underway.pop();
    }
    // With one that stands for any of its kind, it does.
    let closed = group
      .iter()
      .all(|object| self.slot(object.id).is_none_or(|slot| !slot.summary || slot.closed));
    let mut origins = Vec::new();
    let followed = group.iter().all(|object| {
      self
        .slot(object.id)
        .map_or(&Origins::Own, |slot| &slot.origins)
        .collect(object.id, &mut origins)
    });
    let origins = match followed {
      true => Origins::of(id, origins),
      false => Origins::Many,
    };
    let declared = group
      .iter()
      .any(|object| self.slot(object.id).is_some_and(|slot| slot.declared));
    let once_declared = group
      .iter()
      .find_map(|object| self.slot(object.id).and_then(|slot| slot.once_declared.clone()));
    // What one of them was given up on for, if any was.
    let why = group
      .iter()
      .find_map(|object| self.slot(object.id).and_then(|slot| slot.why.clone()));
    // It stands for each of them: made when the last of them was.
    let born = group
      .iter()
      .filter_map(|object| self.slot(object.id).map(|slot| slot.born))
      .max()
      .unwrap_or(id);
    // Each object folded into it is now also it.
    for object in group {
      if object.id != id
        && let Some(slot) = self.slot(object.id)
        && !slot.folded
      {
        let mut slot = (**slot).clone();
        slot.folded = true;
        self.put(object.id, slot);
      }
    }
    self.put(
      id,
      Slot {
        ty: contents,
        summary: true,
        written: 0,
        lost: false,
        born,
        declared,
        once_declared,
        folded: false,
        closed,
        origins,
        group: None,
        private: false,
        why,
      },
    );
    let others = group.iter().filter(|object| object.id != id);
    folding.done.push(Folded {
      members: others
        .filter_map(|object| Some((object.id, self.slot(object.id)?.clone())))
        .collect(),
      into: id,
    });
    ObjectRef { kind, id }
  }

  /// [`Heap::compact`] for what the object named `id` holds.
  fn compact_slot(&mut self, id: ObjId) {
    let Some(slot) = self.slot(id).cloned() else {
      return;
    };
    // Nothing to fold: compacting would leave it as it is.
    if !slot.ty.has_objects_to_fold() {
      return;
    }
    let mut ty = slot.ty.clone();
    self.compact(&mut ty);
    let slot = Slot {
      ty,
      summary: slot.summary,
      written: 0,
      born: slot.born,
      lost: slot.lost,
      declared: slot.declared,
      once_declared: slot.once_declared.clone(),
      folded: slot.folded,
      closed: slot.closed,
      origins: slot.origins.clone(),
      group: slot.group,
      private: slot.private,
      why: slot.why.clone(),
    };
    self.put(id, slot);
  }

  /// `ty` with every reference replaced by what the object holds, all the way down: the type
  /// as it is shown, which does not depend on the store. An object that refers to itself is
  /// shown without what it holds the second time.
  pub fn detach(&self, ty: &Ty) -> Ty {
    let mut ty = ty.clone();
    let mut left = MAX_DETACHED_SIZE;
    self.detach_at(&mut ty, &mut Vec::new(), &mut left);
    ty
  }

  fn detach_at(&self, ty: &mut Ty, inside: &mut Vec<ObjId>, left: &mut usize) {
    if *left == 0 {
      *ty = Ty::External;
      return;
    }
    *left -= 1;
    if let Ty::Ref(object) = ty {
      let object = *object;
      let mut contents = self.contents(object);
      if inside.contains(&object.id) {
        *ty = match contents {
          Ty::Instance { class, name, .. } => Ty::Instance {
            class,
            name,
            attrs: Default::default(),
            partial: true,
          },
          _ => unknown(object.kind),
        };
        return;
      }
      inside.push(object.id);
      for child in contents.children_mut() {
        self.detach_at(child, inside, left);
      }
      inside.pop();
      *ty = contents;
    } else {
      for child in ty.children_mut() {
        self.detach_at(child, inside, left);
      }
    }
    // Apart from the store, a dict's keys are no longer objects in it.
    if ty.keyed_by_objects()
      && let Ty::Dict { entries, .. } | Ty::Set(_, _, entries) = ty
    {
      *entries = None;
    }
    // Two objects of one class are shown as one. The keys a dict names stay as they are.
    if ty.key_names().is_none()
      && let Ty::Union(members) = ty
    {
      *ty = Ty::union(std::mem::take(members));
    }
  }

  /// The reverse of [`Heap::detach`]: `ty` with every object in it put in the store, as one
  /// that stands for any of its kind. For a value that comes from outside the program state.
  pub fn attach(&mut self, ty: &Ty) -> Ty {
    let mut ty = ty.clone();
    for child in ty.children_mut() {
      *child = self.attach(child);
    }
    self.alloc_summary(ty)
  }
}

/// Why an object was given up on: what did it, and where. Recorded only while the run explains
/// what it gives up on (see [`explaining`]).
#[derive(Debug)]
pub struct GivenUp {
  /// What gave it up, in words, outermost first: "handed to code that is not followed".
  pub reasons: Vec<Rc<str>>,
  /// Where: the call sites that led there, outermost first, and last the expression being
  /// worked out when it was given up on. Each is a module and a range in it.
  pub at: Vec<Site>,
  /// The record of another object, given up on before, that this one was given up on for (a
  /// value set on an object given up on is reached through it).
  pub because: Option<Rc<GivenUp>>,
}

thread_local! {
  /// Whether this run records why objects are given up on.
  static EXPLAINING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
  /// Whether the project being checked assigns `__class__` anywhere.
  static CLASSES_MAY_CHANGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
  /// Why each module variable was last made to hold something not known, by module and name,
  /// when the run explains that.
  static MODULE_VARIABLES_WHY: std::cell::RefCell<crate::hash::HashMap<(usize, String), Rc<GivenUp>>> =
    std::cell::RefCell::new(Default::default());
  /// What is giving objects up right now, outermost first, as far as anything has said.
  static REASONS: std::cell::RefCell<Vec<Rc<str>>> = const { std::cell::RefCell::new(Vec::new()) };
  /// The call sites being followed, outermost first, and the expression being worked out.
  static SITES: std::cell::RefCell<Vec<Site>> =
    const { std::cell::RefCell::new(Vec::new()) };
  /// The record of an object given up on before, that what is given up on now is for.
  static BECAUSE: std::cell::RefCell<Option<Rc<GivenUp>>> = const { std::cell::RefCell::new(None) };
}

/// Whether this run records why objects are given up on.
pub fn explaining() -> bool {
  EXPLAINING.with(|on| on.get())
}

/// Says, for the project checked from now on in this thread, whether it assigns `__class__`
/// anywhere: where it does, an object handed to code that is not followed may have been given
/// another class there.
pub fn set_classes_may_change(may: bool) {
  CLASSES_MAY_CHANGE.with(|cell| cell.set(may));
  MODULE_VARIABLES_WHY.with(|why| why.borrow_mut().clear());
}

/// Notes, when the run explains what it gives up on, why module `module`'s variable `name` is
/// now made to hold something not known: for what is giving up now, where.
pub fn note_module_variable_given_up(module: usize, name: &str) {
  if let Some(why) = given_up() {
    MODULE_VARIABLES_WHY.with(|all| {
      all.borrow_mut().insert((module, name.to_string()), why);
    });
  }
}

/// Why module `module`'s variable `name` was last made to hold something not known, if the run
/// noted that.
pub fn module_variable_why(module: usize, name: &str) -> Option<Rc<GivenUp>> {
  MODULE_VARIABLES_WHY.with(|all| all.borrow().get(&(module, name.to_string())).cloned())
}

/// Records, from now on in this thread, why objects are given up on (or no longer does).
pub fn set_explaining(on: bool) {
  EXPLAINING.with(|explaining| explaining.set(on));
  SITES.with(|sites| sites.borrow_mut().clear());
}

/// Runs `work` with objects it gives up on given up on for `reason`.
pub fn giving_up_for<T>(reason: &'static str, work: impl FnOnce() -> T) -> T {
  if !explaining() {
    return work();
  }
  REASONS.with(|reasons| reasons.borrow_mut().push(Rc::from(reason)));
  let result = work();
  REASONS.with(|reasons| reasons.borrow_mut().pop());
  result
}

/// A place in the program: a module, and a range in it.
pub type Site = (usize, diagnostics::TextRange);

/// The expression being worked out is at `range` in `module`: the last of the sites. Returns
/// the one it replaces, for [`restore_site`] once this one is worked out.
pub fn note_site(module: usize, range: diagnostics::TextRange) -> Option<Site> {
  if !explaining() {
    return None;
  }
  SITES.with(|sites| {
    let mut sites = sites.borrow_mut();
    match sites.last_mut() {
      Some(last) => Some(std::mem::replace(last, (module, range))),
      None => {
        sites.push((module, range));
        None
      }
    }
  })
}

/// The expression [`note_site`] replaced is the one being worked out again.
pub fn restore_site(previous: Option<Site>) {
  let Some(previous) = previous else {
    return;
  };
  SITES.with(|sites| {
    if let Some(last) = sites.borrow_mut().last_mut() {
      *last = previous;
    }
  });
}

/// A call is being followed from the expression last noted: it stays among the sites, and what
/// the body works out comes after it. Returns how many sites there were, for
/// [`leave_call_site`].
pub fn enter_call_site() -> usize {
  if !explaining() {
    return 0;
  }
  SITES.with(|sites| {
    let mut sites = sites.borrow_mut();
    let depth = sites.len();
    let last = sites.last().copied();
    sites.extend(last);
    depth
  })
}

/// The call [`enter_call_site`] entered is over: the sites are as they were then.
pub fn leave_call_site(depth: usize) {
  if !explaining() {
    return;
  }
  SITES.with(|sites| sites.borrow_mut().truncate(depth.max(1)));
}

/// Why what is given up on now is, if the run explains that.
pub fn given_up() -> Option<Rc<GivenUp>> {
  if !explaining() {
    return None;
  }
  Some(Rc::new(GivenUp {
    reasons: REASONS.with(|reasons| {
      let mut said: Vec<Rc<str>> = reasons.borrow().clone();
      said.dedup();
      said
    }),
    at: SITES.with(|sites| sites.borrow().clone()),
    because: BECAUSE.with(|because| because.borrow().clone()),
  }))
}

impl Heap {
  /// Why every object there was was last given up on at once on this path (and, mostly, what
  /// every variable held forgotten with them), if the run explains that and it was.
  pub fn all_dropped_why(&self) -> Option<Rc<GivenUp>> {
    self.dropped_why.clone()
  }

  /// Why the object was given up on, if the run explains that and it was.
  pub fn why(&self, object: ObjectRef) -> Option<Rc<GivenUp>> {
    if object.id < self.dropped_before {
      return self.dropped_why.clone();
    }
    get(self.slots.as_ref(), object.id).and_then(|slot| slot.why.clone())
  }
}

impl Heap {
  /// Whether the object is shown without what it holds because it existed before the body
  /// being worked out was defined (see [`Heap::forget_values`]).
  pub fn is_stale(&self, object: ObjectRef) -> bool {
    self.stale(object.id)
  }
}

/// [`giving_up_for`], unless something has already said why objects are being given up on now:
/// for a general reason that the one already given says better.
pub fn giving_up_unless_said<T>(reason: &'static str, work: impl FnOnce() -> T) -> T {
  let said = explaining() && REASONS.with(|reasons| !reasons.borrow().is_empty());
  if said {
    work()
  } else {
    giving_up_for(reason, work)
  }
}

/// [`giving_up_for`], with a reason worked out only when the run explains what it gives up on:
/// one that names something (`changed by \`hook\`, which may run ...`).
pub fn giving_up_because<T>(reason: impl FnOnce() -> String, work: impl FnOnce() -> T) -> T {
  if !explaining() {
    return work();
  }
  REASONS.with(|reasons| reasons.borrow_mut().push(Rc::from(reason())));
  let result = work();
  REASONS.with(|reasons| reasons.borrow_mut().pop());
  result
}

/// Runs `work` with what it gives up on given up on because of `because`, another object's
/// record, as well as for the reasons given.
pub fn giving_up_after<T>(because: Option<Rc<GivenUp>>, work: impl FnOnce() -> T) -> T {
  if !explaining() || because.is_none() {
    return work();
  }
  let outer = BECAUSE.with(|current| current.replace(because));
  let result = work();
  BECAUSE.with(|current| *current.borrow_mut() = outer);
  result
}

/// A reason in force while it is held, for code where a closure would be awkward: what is given
/// up on until it is dropped is given up on for it, if it is `Some` and the run explains.
pub struct GivingUp(bool);

impl GivingUp {
  pub fn new(reason: Option<String>) -> GivingUp {
    match reason {
      Some(reason) if explaining() => {
        REASONS.with(|reasons| reasons.borrow_mut().push(Rc::from(reason)));
        GivingUp(true)
      }
      _ => GivingUp(false),
    }
  }
}

impl Drop for GivingUp {
  fn drop(&mut self) {
    if self.0 {
      REASONS.with(|reasons| reasons.borrow_mut().pop());
    }
  }
}

/// Module `module` is being run (imported): what it gives up on is reached from its start, not
/// through whatever was worked out before. Returns the sites as they were, for
/// [`leave_module_site`].
pub fn enter_module_site(module: usize) -> Vec<Site> {
  if !explaining() {
    return Vec::new();
  }
  SITES.with(|sites| {
    // The module's start, kept, and after it what is being worked out, at first the same.
    let start = (module, diagnostics::TextRange::default());
    std::mem::replace(&mut *sites.borrow_mut(), vec![start, start])
  })
}

/// The module [`enter_module_site`] entered has run: the sites are as they were then.
pub fn leave_module_site(outer: Vec<Site>) {
  if !explaining() {
    return;
  }
  SITES.with(|sites| *sites.borrow_mut() = outer);
}

thread_local! {
  /// The objects written into while nothing was known of what they held, in order (see
  /// [`note_wrote_unknown`]).
  static WROTE_UNKNOWN: std::cell::RefCell<Vec<ObjId>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Object `id` is written into while nothing is known of what it holds: what is written is not
/// kept in it, as it holds anything already. Where it is known, the write is there.
pub fn note_wrote_unknown(id: ObjId) {
  WROTE_UNKNOWN.with(|log| log.borrow_mut().push(id));
}

/// How many writes into objects nothing was known of have been noted: where a later
/// [`wrote_unknown_since`] starts.
pub fn wrote_unknown_mark() -> usize {
  WROTE_UNKNOWN.with(|log| log.borrow().len())
}

/// The objects written into while nothing was known of them since `mark`, each once.
pub fn wrote_unknown_since(mark: usize) -> Vec<ObjId> {
  let mut wrote: Vec<ObjId> =
    WROTE_UNKNOWN.with(|log| log.borrow().get(mark..).unwrap_or_default().to_vec());
  wrote.sort_unstable();
  wrote.dedup();
  wrote
}

/// Forgets the writes noted since `mark`: they were made in a state that is put back.
pub fn forget_wrote_unknown_since(mark: usize) {
  WROTE_UNKNOWN.with(|log| log.borrow_mut().truncate(mark));
}

/// Forgets the writes noted so far: nothing that started before now is looking at them.
pub fn clear_wrote_unknown() {
  WROTE_UNKNOWN.with(|log| log.borrow_mut().clear());
}

// What a call followed to its end read and did, so that it can be taken again while what it
// read is as it was (see `TyCheck::eval_body`).

thread_local! {
  /// How many recordings are in progress: while any is, reads are logged.
  static RECORDING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
  /// The objects read while recording, in order, for every recording in progress.
  static READ_LOG: std::cell::RefCell<Vec<ObjId>> = const { std::cell::RefCell::new(Vec::new()) };
  /// The searches for objects of a kind made while recording.
  static QUERY_LOG: std::cell::RefCell<Vec<Query>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A search of the store for the objects of a kind, and what it found.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
  kind: ObjectKind,
  which: Which,
  among: Among,
  found: Vec<ObjId>,
}

/// Where a recording began in the logs.
pub struct Recording {
  reads_from: usize,
  queries_from: usize,
}

/// Starts recording what is read of any store.
pub fn start_recording() -> Recording {
  RECORDING.with(|depth| depth.set(depth.get() + 1));
  Recording {
    reads_from: READ_LOG.with(|log| log.borrow().len()),
    queries_from: QUERY_LOG.with(|log| log.borrow().len()),
  }
}

/// Stops the recording `recording` began: what was read since, and what was searched for.
/// Recordings around it keep what it saw too.
pub fn finish_recording(recording: Recording) -> (Vec<ObjId>, Vec<Query>) {
  // Recordings around this one need only which objects were read: the log's tail is left as
  // that, so that each of them sorts what is new to it and little else.
  let reads: Vec<ObjId> = READ_LOG.with(|log| {
    let mut log = log.borrow_mut();
    log[recording.reads_from..].sort_unstable();
    let mut reads = log[recording.reads_from..].to_vec();
    reads.dedup();
    log.truncate(recording.reads_from);
    log.extend_from_slice(&reads);
    reads
  });
  let queries = QUERY_LOG.with(|log| log.borrow()[recording.queries_from..].to_vec());
  let depth = RECORDING.with(|depth| {
    depth.set(depth.get() - 1);
    depth.get()
  });
  if depth == 0 {
    READ_LOG.with(|log| log.borrow_mut().clear());
    QUERY_LOG.with(|log| log.borrow_mut().clear());
  }
  (reads, queries)
}

/// A call taken again from what it did before read these: recordings around it read them too.
pub fn note_reads(reads: &[ObjId], queries: &[Query]) {
  if RECORDING.with(|depth| depth.get() == 0) {
    return;
  }
  READ_LOG.with(|log| log.borrow_mut().extend_from_slice(reads));
  QUERY_LOG.with(|log| log.borrow_mut().extend_from_slice(queries));
}

/// What importing a module did (5.3.1): each object its body wrote, as it was when the body
/// began, or, for one a module it imported made, as that module left it; and as the body left
/// it.
#[derive(Debug, Clone, Default)]
pub struct Effects {
  written: Vec<(ObjId, Rc<Slot>, Rc<Slot>)>,
  dropped_before: ObjId,
}

impl Effects {
  /// Whether the import wrote nothing that was there before it.
  pub fn is_empty(&self) -> bool {
    self.written.is_empty()
  }

  /// The objects the import wrote.
  pub fn objects(&self) -> impl Iterator<Item = ObjectRef> + '_ {
    self.written.iter().map(|(id, _, after)| ObjectRef {
      kind: kind_of(&after.ty).unwrap_or(ObjectKind::Instance(0)),
      id: *id,
    })
  }
}

/// What a call read of objects that existed when it began, as it found them.
pub struct Seen {
  slots: Vec<(ObjId, Option<Rc<Slot>>)>,
  /// Searches by kind, each with what it found among those objects.
  queries: Vec<Query>,
  dropped_before: ObjId,
  stale_before: ObjId,
}

/// What a call wrote: to objects that existed when it began, and the objects it made.
pub struct Changes {
  written: Vec<(ObjId, Rc<Slot>)>,
  made: Vec<(ObjId, Rc<Slot>)>,
}

impl Heap {
  /// What `reads` and `queries` saw in this store, which is the store as a call began at
  /// `mark`: only objects that existed then count.
  pub fn seen(&self, reads: &[ObjId], queries: &[Query], mark: Mark) -> Seen {
    let existed = |id: &ObjId| *id < mark.next_object;
    Seen {
      slots: reads
        .iter()
        .filter(|id| existed(id))
        .map(|id| (*id, get(self.slots.as_ref(), *id).cloned()))
        .collect(),
      queries: queries
        .iter()
        .map(|query| Query {
          kind: query.kind,
          which: query.which.clone(),
          among: query.among,
          found: query.found.iter().copied().filter(existed).collect(),
        })
        .collect(),
      dropped_before: self.dropped_before,
      stale_before: self.stale_before,
    }
  }

  /// Whether this store is, in what `seen` records, as it was then: each object read holds
  /// what it held, and each search finds what it found.
  pub fn still_sees(&self, seen: &Seen) -> bool {
    self.dropped_before == seen.dropped_before
      && self.stale_before == seen.stale_before
      && seen.slots.iter().all(|(id, slot)| {
        match (get(self.slots.as_ref(), *id), slot) {
          (Some(now), Some(then)) => Rc::ptr_eq(now, then) || now == then,
          (None, None) => true,
          _ => false,
        }
      })
      && seen.queries.iter().all(|query| {
        let now: Vec<ObjId> = self
          .objects_which_now(query.kind, &query.which, query.among)
          .iter()
          .map(|object| object.id)
          .collect();
        now == query.found
      })
  }

  /// What was written to this store since `before`, a store it came from at `mark`.
  pub fn changes_since(&self, before: &Heap, mark: Mark) -> Changes {
    let mut written = Vec::new();
    let mut made = Vec::new();
    for id in diverged(&self.writes, &before.writes) {
      let Some(slot) = get(self.slots.as_ref(), id).cloned() else {
        continue;
      };
      match id < mark.next_object {
        true => written.push((id, slot)),
        false => made.push((id, slot)),
      }
    }
    Changes { written, made }
  }

  /// What running a module's body, from `start`, did: see [`Effects`]. `marks` and `at_marks`
  /// are the moments the modules run so far ended, and the store then: an object made by a
  /// module the body imported was as that module left it at the first mark after it was made,
  /// which is how it is put back between programs. One the body itself made is put back as the
  /// body left it, and is not part of what it did.
  pub fn effects_since(&self, start: &Heap, marks: &[Mark], at_marks: &[Heap]) -> Effects {
    let mut seen = crate::hash::HashSet::default();
    let mut written = Vec::new();
    for id in diverged(&self.writes, &start.writes) {
      if id < start.dropped_before || !seen.insert(id) {
        continue;
      }
      let Some(after) = get(self.slots.as_ref(), id).cloned() else {
        continue;
      };
      let before = match get(start.slots.as_ref(), id) {
        Some(before) => Some(before.clone()),
        None => marks
          .iter()
          .position(|mark| id < mark.next_object)
          .and_then(|index| at_marks.get(index))
          .and_then(|then| get(then.slots.as_ref(), id).cloned()),
      };
      let Some(before) = before else {
        continue;
      };
      if Rc::ptr_eq(&before, &after) || *before == *after {
        continue;
      }
      written.push((id, before, after));
    }
    Effects {
      written,
      dropped_before: self.dropped_before,
    }
  }

  /// A module that ran in an earlier program is imported in this one, where it is not run
  /// again: what its body did there is done here (5.3.1). An object that is as the body found
  /// it there becomes as the body left it. One that is neither as the body found it nor as it
  /// left it was changed otherwise here, by this program or by a module the body found had
  /// run: what the body does to it here is not known, and it is returned, to be given up on.
  /// Whether [`Heap::redo`] would give up on an object that something is known of here: one
  /// `effects` write that is neither as the import found it nor as it left it.
  pub fn redo_gives_up(&self, effects: &Effects) -> bool {
    effects.written.iter().any(|(id, before, after)| {
      if *id < self.dropped_before {
        return false;
      }
      let Some(now) = get(self.slots.as_ref(), *id) else {
        return false;
      };
      let same = |other: &Rc<Slot>| Rc::ptr_eq(now, other) || **now == **other;
      !same(after) && !same(before) && !now.lost && !admits_anything(&now.ty)
    })
  }

  pub fn redo(&mut self, effects: &Effects) -> Vec<ObjectRef> {
    if effects.dropped_before > self.dropped_before {
      self.forget_all();
    }
    let mut changed = Vec::new();
    for (id, before, after) in &effects.written {
      if *id < self.dropped_before {
        continue;
      }
      let now = get(self.slots.as_ref(), *id).cloned();
      let same = |slot: &Rc<Slot>, other: &Rc<Slot>| Rc::ptr_eq(slot, other) || **slot == **other;
      match now {
        Some(now) if same(&now, after) => {}
        Some(now) if !same(&now, before) => changed.push(ObjectRef {
          kind: kind_of(&after.ty).unwrap_or(ObjectKind::Instance(0)),
          id: *id,
        }),
        _ => self.put(*id, (**after).clone()),
      }
    }
    changed
  }

  /// Does again what `changes` record, with a new object for each one made then. Returns the
  /// name each of those now has, by its old one.
  pub fn replay(&mut self, changes: &Changes) -> crate::hash::HashMap<ObjId, ObjId> {
    let renamed: crate::hash::HashMap<ObjId, ObjId> = changes
      .made
      .iter()
      .map(|(id, _)| (*id, fresh_id()))
      .collect();
    let rename = |id: ObjId| renamed.get(&id).copied().unwrap_or(id);
    for (id, slot) in changes.written.iter().chain(&changes.made) {
      let mut slot = (**slot).clone();
      if !renamed.is_empty() {
        slot.ty.rename_objects(&rename);
        slot.origins = slot.origins.renamed(rename(*id), &rename);
        slot.group = slot.group.map(rename);
      }
      self.put(rename(*id), slot);
    }
    renamed
  }
}

