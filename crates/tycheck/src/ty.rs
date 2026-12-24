//! The type representation.
//!
//! Two ideas carried over from duckstruct:
//!
//! - **Values are types.** A primitive type optionally carries the value known at check time:
//!   `Int(Some(1))` is the type of the literal `1`, `Int(None)` is any `int`.
//! - **Duck constraints.** An unannotated parameter starts as [`Ty::External`] and becomes a
//!   [`Ty::Duck`] listing the attributes the function body uses on it.
//!
//! Types from different control-flow paths are combined with [`Ty::join`].
//!
//! A value that can change (an instance, list, set or dict) is a [`Ty::Ref`] to an object in the
//! store, [`crate::heap::Heap`], which holds what the object contains. Two names for one object
//! are two references to it, so a change through either is seen through both.

use std::fmt;
use std::mem::discriminant;

use crate::hash::IndexMap;

/// Names one object in the store.
pub type ObjId = u32;

/// A mutable object in the store: an instance, list, set or dict. What it holds is kept there,
/// once, however many values refer to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObjectRef {
  pub kind: ObjectKind,
  pub id: ObjId,
}

/// Which of the two set types of Python one is of (3.2.6, "Set types").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetKind {
  /// `set`, which can be changed.
  Set,
  /// `frozenset`, which holds for good what it was made with.
  Frozen,
}

impl SetKind {
  /// The name of the type.
  pub fn name(self) -> &'static str {
    match self {
      SetKind::Set => "set",
      SetKind::Frozen => "frozenset",
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectKind {
  Instance(ClassId),
  List,
  Set(SetKind),
  Dict,
  /// An object of `object` itself, as `object()` makes one (a sentinel): it holds nothing, and
  /// is in the store only to be the object it is.
  Plain,
  /// A function's `__dict__` (see `Ty::Function`): a dict, which only the function holds. It is
  /// a kind of its own so that no other dict is ever taken to be it, nor it any other, even
  /// where the store does not have it (made on a path since put back, as in a definition
  /// check).
  FunctionDict,
}

/// The duck attribute that stands for being called.
pub const CALL: &str = "__call__";

/// The duck attribute that stands for being iterated over.
pub const ITER: &str = "__iter__";

pub type FuncId = usize;
pub type ClassId = usize;

/// Most keys a dict's type names one by one; see [`Ty::named_keys`].
pub const MAX_NAMED_KEYS: usize = 128;

thread_local! {
  /// Joining the passes of a loop (see `widening_strings`).
  static WIDENING_STRINGS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `join` with different strings joined into a string, as the passes of a loop are: a
/// value that is a different string each pass (`text = text + "x"`) is then a string from
/// the second, and the loop settles. Values the same on both sides are not joined at all.
pub fn widening_strings<T>(join: impl FnOnce() -> T) -> T {
  let outer = WIDENING_STRINGS.with(|w| w.replace(true));
  let result = join();
  WIDENING_STRINGS.with(|w| w.set(outer));
  result
}

/// Most keys a dict is followed key by key under; see [`Entries`].
pub const MAX_ENTRIES: usize = 64;

/// What a dict holds under each of the keys it may hold, when those are all the keys it may
/// hold: `{"a": 1}`, `{Model: [...]}`, a class's `__dict__`, the `**kwargs` of a call. Once a key
/// that is not known is put in, they are no longer all: the dict is what its key and value types
/// say, and what it is still known to hold is kept apart (see [`Ty::Dict`]).
pub type Entries = IndexMap<Key, Entry>;

/// A key a dict is followed under: a string written out, a class (which is hashed by
/// identity, so that two of them are two keys), `None`, or an object that is exactly one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
  Str(RcStr),
  Class(ClassId, RcStr),
  None,
  /// An instance, exactly one object, as peewee's rows are keyed by its fields. The flag says
  /// whether its class compares by identity alone (defines no `__eq__`): then no other key is
  /// equal to it. Otherwise another key may be (two points of equal coordinates, which the
  /// dict takes to be one key), so what is put under either may be under the other.
  Object(ObjectRef, bool),
}

impl Key {
  /// The key that a value is, if it is one a dict is followed under.
  pub fn of(ty: &Ty) -> Option<Key> {
    match ty {
      Ty::Str(Some(name)) => Some(Key::Str(name.clone())),
      Ty::Class { id, name } => Some(Key::Class(*id, name.clone())),
      Ty::None => Some(Key::None),
      _ => None,
    }
  }

  /// The value the key is.
  pub fn ty(&self) -> Ty {
    match self {
      Key::Str(name) => Ty::Str(Some(name.clone())),
      Key::Class(id, name) => Ty::Class {
        id: *id,
        name: name.clone(),
      },
      Key::None => Ty::None,
      Key::Object(object, _) => Ty::Ref(*object),
    }
  }

  /// The string the key is, if it is one.
  pub fn name(&self) -> Option<&str> {
    match self {
      Key::Str(name) => Some(name),
      Key::Class(..) | Key::None | Key::Object(..) => None,
    }
  }

  /// Whether a dict may take this key and `other`, a different one, to be the same key: one of
  /// them is an object whose class decides for itself what it is equal to. Strings, classes,
  /// `None` and objects compared by identity are each equal only to themselves.
  pub fn may_equal(&self, other: &Key) -> bool {
    self != other && (self.compares_by_value() || other.compares_by_value())
  }

  /// Whether the key is an object whose class defines what it is equal to.
  pub fn compares_by_value(&self) -> bool {
    matches!(self, Key::Object(_, false))
  }
}

impl From<String> for Key {
  fn from(name: String) -> Self {
    Key::Str(name.into())
  }
}

impl From<&str> for Key {
  fn from(name: &str) -> Self {
    Key::Str(name.into())
  }
}

/// What a dict holds under one key, and whether that key is certainly there.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
  pub value: Ty,
  pub present: bool,
}

/// A part of a type that copies of it share rather than copy: what an object's attributes, a
/// dict's entries or a list's items are. Joining the states of two paths copies and compares
/// the types in them, most of which the paths did not change: shared, a copy costs nothing and
/// two that are the same are seen to be equal at once. Changing one through a copy changes
/// that copy alone.
#[derive(Debug, Default)]
pub struct Shared<T>(std::rc::Rc<T>);

impl<T> Shared<T> {
  pub fn new(value: T) -> Self {
    Shared(std::rc::Rc::new(value))
  }
}

impl<T: Clone> Shared<T> {
  /// The value, copied only if something else shares it.
  pub fn into_inner(self) -> T {
    std::rc::Rc::unwrap_or_clone(self.0)
  }
}

impl<T> Clone for Shared<T> {
  fn clone(&self) -> Self {
    Shared(std::rc::Rc::clone(&self.0))
  }
}

impl<T> std::ops::Deref for Shared<T> {
  type Target = T;
  fn deref(&self) -> &T {
    &self.0
  }
}

impl<T: Clone> std::ops::DerefMut for Shared<T> {
  fn deref_mut(&mut self) -> &mut T {
    std::rc::Rc::make_mut(&mut self.0)
  }
}

impl<T: PartialEq> PartialEq for Shared<T> {
  fn eq(&self, other: &Self) -> bool {
    std::rc::Rc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
  }
}

impl<A, T: FromIterator<A>> FromIterator<A> for Shared<T> {
  fn from_iter<I: IntoIterator<Item = A>>(items: I) -> Self {
    Shared::new(items.into_iter().collect())
  }
}

impl<'a, T> IntoIterator for &'a Shared<T>
where
  &'a T: IntoIterator,
{
  type Item = <&'a T as IntoIterator>::Item;
  type IntoIter = <&'a T as IntoIterator>::IntoIter;
  fn into_iter(self) -> Self::IntoIter {
    (&*self.0).into_iter()
  }
}

impl<T> From<T> for Shared<T> {
  fn from(value: T) -> Self {
    Shared::new(value)
  }
}

/// What is known of a `str` held in [`Ty::StrAround`]: its text starts with `start` and ends
/// with `end` (which may overlap where the text is short).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StrAround {
  pub start: String,
  pub end: String,
}

/// The class of coroutines.
const COROUTINE: &str = "types.CoroutineType";

/// Text a type holds (a string's value, a class's or a module's name): shared between the
/// copies of the type, so that copying it only counts another holder. Compared, hashed,
/// ordered and shown as the text it is, as a `String` would be.
#[derive(Clone, Default, PartialOrd, Ord)]
pub struct RcStr(std::rc::Rc<str>);

impl RcStr {
  pub fn as_str(&self) -> &str {
    &self.0
  }
}

impl std::ops::Deref for RcStr {
  type Target = str;
  fn deref(&self) -> &str {
    &self.0
  }
}

impl AsRef<str> for RcStr {
  fn as_ref(&self) -> &str {
    &self.0
  }
}

impl std::borrow::Borrow<str> for RcStr {
  fn borrow(&self) -> &str {
    &self.0
  }
}

impl PartialEq for RcStr {
  fn eq(&self, other: &RcStr) -> bool {
    std::rc::Rc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
  }
}

impl Eq for RcStr {}

impl std::hash::Hash for RcStr {
  fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
    // As the text, so that a map keyed by these is looked up by `&str`.
    self.0.hash(state)
  }
}

impl PartialEq<str> for RcStr {
  fn eq(&self, other: &str) -> bool {
    &*self.0 == other
  }
}

impl PartialEq<&str> for RcStr {
  fn eq(&self, other: &&str) -> bool {
    &*self.0 == *other
  }
}

impl PartialEq<String> for RcStr {
  fn eq(&self, other: &String) -> bool {
    &*self.0 == other.as_str()
  }
}

impl PartialEq<RcStr> for str {
  fn eq(&self, other: &RcStr) -> bool {
    self == &*other.0
  }
}

impl PartialEq<RcStr> for &str {
  fn eq(&self, other: &RcStr) -> bool {
    *self == &*other.0
  }
}

impl PartialEq<RcStr> for String {
  fn eq(&self, other: &RcStr) -> bool {
    self.as_str() == &*other.0
  }
}

impl From<String> for RcStr {
  fn from(text: String) -> RcStr {
    RcStr(text.into())
  }
}

impl From<&str> for RcStr {
  fn from(text: &str) -> RcStr {
    RcStr(text.into())
  }
}

impl From<&String> for RcStr {
  fn from(text: &String) -> RcStr {
    RcStr(text.as_str().into())
  }
}

impl From<RcStr> for String {
  fn from(text: RcStr) -> String {
    text.0.to_string()
  }
}

impl std::fmt::Display for RcStr {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    std::fmt::Display::fmt(&*self.0, f)
  }
}

impl std::fmt::Debug for RcStr {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    std::fmt::Debug::fmt(&*self.0, f)
  }
}

/// The members of a union: shared between the copies of the type, so that copying a union
/// only counts another holder. Read as a slice; changed (see [`Members::make_mut`]) or taken
/// apart (see [`Members::into_vec`]) after copying the list only where another holds it too.
#[derive(Clone, Default)]
pub struct Members(std::rc::Rc<Vec<Ty>>);

impl Members {
  /// The members, to change: copied first if another holds them too.
  pub fn make_mut(&mut self) -> &mut Vec<Ty> {
    std::rc::Rc::make_mut(&mut self.0)
  }

  /// The members, taken out: copied if another holds them too.
  pub fn into_vec(self) -> Vec<Ty> {
    std::rc::Rc::try_unwrap(self.0).unwrap_or_else(|shared| (*shared).clone())
  }
}

impl std::ops::Deref for Members {
  type Target = [Ty];
  fn deref(&self) -> &[Ty] {
    &self.0
  }
}

impl PartialEq for Members {
  fn eq(&self, other: &Self) -> bool {
    std::rc::Rc::ptr_eq(&self.0, &other.0) || self.0 == other.0
  }
}

impl From<Vec<Ty>> for Members {
  fn from(members: Vec<Ty>) -> Self {
    Members(std::rc::Rc::new(members))
  }
}

impl FromIterator<Ty> for Members {
  fn from_iter<I: IntoIterator<Item = Ty>>(iter: I) -> Self {
    Members(std::rc::Rc::new(iter.into_iter().collect()))
  }
}

impl IntoIterator for Members {
  type Item = Ty;
  type IntoIter = std::vec::IntoIter<Ty>;
  fn into_iter(self) -> Self::IntoIter {
    self.into_vec().into_iter()
  }
}

impl<'a> IntoIterator for &'a Members {
  type Item = &'a Ty;
  type IntoIter = std::slice::Iter<'a, Ty>;
  fn into_iter(self) -> Self::IntoIter {
    self.0.iter()
  }
}

impl std::fmt::Debug for Members {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    self.0.fmt(f)
  }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
  Int(Option<i64>),
  Float(Option<f64>),
  Str(Option<RcStr>),
  /// A `str` whose text is not all known, but is known to start with `start` and end with
  /// `end`: what an f-string, a `%` format, `str.format` or `+` gives where the text written
  /// out is known and what is put in is not (`f".unicode{version}"`). Anywhere else it is a
  /// `str` as `Str(None)` is. Made by [`Ty::str_around`], never with both empty.
  StrAround(std::rc::Rc<StrAround>),
  Bool(Option<bool>),
  None,
  Function {
    id: FuncId,
    /// Parameter names with their inferred constraints.
    params: Shared<Vec<(String, Ty)>>,
    /// Return type inferred from the definition alone; calls re-evaluate the body for precision.
    ret: Shared<Ty>,
    /// The function's `__dict__` (data model 3.2): a dict in the store, made when the `def`
    /// ran, holding what is set on the function. `None` where it is not known which run of
    /// the `def` made the function (two joined), or it was made where nothing was run: what
    /// is set on it is then not followed.
    dict: Option<ObjectRef>,
  },
  Class {
    id: ClassId,
    name: RcStr,
  },
  /// A mutable object, by reference: what it holds is in the store. Every value in the program
  /// state that is an instance, list, set or dict is one of these.
  Ref(ObjectRef),
  /// What an instance holds. This is what the store keeps for it, and how an instance is shown
  /// once it is detached from the store; it is not itself a value in the program state.
  Instance {
    class: ClassId,
    name: RcStr,
    /// Attributes set on the instance itself (e.g. by `__init__`).
    attrs: Shared<IndexMap<String, Ty>>,
    /// Some path set attributes that are not listed in `attrs`, so an attribute that is not
    /// listed may or may not be there.
    partial: bool,
  },
  /// A method looked up through an instance: calling it passes `receiver` as the first argument.
  BoundMethod {
    receiver: Box<Ty>,
    /// Always a [`Ty::Function`].
    function: Box<Ty>,
  },
  /// What a list holds: its elements are (the join of) this type, and where they are known,
  /// its items in order. Like [`Ty::Instance`], this, a set and a dict are what the store
  /// keeps.
  List(Box<Ty>, Option<Shared<Vec<Ty>>>),
  /// A tuple with exactly these elements.
  Tuple(Vec<Ty>),
  /// A tuple whose length is not known, each item of this type: `*args` given items of a number
  /// not known. Never `Never` inside: one known to be empty is `Tuple(vec![])`.
  TupleOf(Box<Ty>),
  /// A set: the join of its members, and, where those are all it may hold, which they are, each with
  /// whether it is certainly there (the entries hold no values). What order they come in is never
  /// known. The join always names every member, so that what does not look at them is right too.
  Set(SetKind, Box<Ty>, Option<Shared<Entries>>),
  /// A dict: the join of its keys and of its values, and with [`Entries`], what it holds key by
  /// key. The joins are always kept, so that what does not look at the entries is right too.
  ///
  /// Where other keys may be there besides (something was put in under a key not known),
  /// `entries` is `None`, and `known` is what it holds under the keys it is still known by, if
  /// there are any: of a key not among them, nothing is said. Never under an object.
  Dict {
    key: Box<Ty>,
    value: Box<Ty>,
    entries: Option<Shared<Entries>>,
    known: Option<Shared<Entries>>,
  },
  /// The element type of a collection nothing has been put in yet. Joining it with any type
  /// gives that type. It never leaves the collection: reading an element gives `Unknown`.
  Never,
  /// Among what an object holds under a name: on some path to here, nothing set it. Only ever
  /// one member of the attribute's union, beside what it may be: reading the attribute either
  /// raises there or gives one of the others (see [`Ty::without_absent`]).
  Absent,
  /// `super()` in a method of `class`, called on `receiver`: attributes are looked up in the
  /// classes that come after `class` in the receiver's method resolution order.
  Super {
    class: ClassId,
    receiver: Box<Ty>,
  },
  /// A module or package of the project, by its dotted name. Its attributes are the module's
  /// variables and submodules.
  Module(RcStr),
  /// The dict that is a module of the project's namespace, by the module's dotted name:
  /// `globals()`. Its keys are the module's variables: what is put in it binds them.
  Namespace(RcStr),
  /// Structural requirement: something that can be called this way. Like [`Ty::Duck`], it only
  /// ever describes what a parameter must be, never a value.
  Callable {
    /// Types of the positional arguments it is called with; `None` when calls differ in how
    /// many they pass.
    params: Option<Vec<Ty>>,
    /// Keyword arguments it is called with.
    keywords: Vec<RcStr>,
    ret: Box<Ty>,
  },
  /// Something that can be iterated over. As a requirement on a parameter, each element must
  /// meet the inner requirement, and `Never` inside means no use of an element has been seen
  /// yet. As a value, something that gives these, which may or may not be gone through more
  /// than once (what a `Sequence` or `Iterable` annotation declares).
  Iterable(Box<Ty>),
  /// An iterator giving these (data model, "Iterator Types"): what a generator, a generator
  /// expression, `map`, `filter`, `zip`, `enumerate` or `reversed` gives, or what is declared
  /// `Iterator` or `Generator`. Each item is given once: gone through to the end, it gives
  /// nothing more. Otherwise as [`Ty::Iterable`].
  Iterator(Box<Ty>),
  /// A `range` (Python 2's `xrange`) whose bounds are known: the numbers it gives, in order.
  /// Like a tuple, it is a value, not an object in the store, and nothing changes it. One whose
  /// bounds are not known, or that gives too many to follow one by one, is an
  /// [`Ty::Iterable`] of `int`.
  Range(Vec<i64>),
  /// Structural requirement: any object providing these attributes. Being called is the
  /// attribute [`CALL`], whose type is a [`Ty::Callable`]; being iterated over is [`ITER`],
  /// whose type is a [`Ty::Iterable`].
  Duck(IndexMap<RcStr, DuckAttr>),
  /// A value whose type is taken on trust from an annotation rather than worked out: a
  /// number, string or other value that is not an object in the store (an object's slot says
  /// so itself). What is inferred from one rests on the annotation being true.
  Declared(Box<Ty>),
  /// What `keys()`, `values()` or `items()` of a dict gives: not a copy, but a view of the
  /// dict (the first field, a reference to it) that shows whatever it holds when looked at.
  View(Box<Ty>, ViewOf),
  /// A function or class of the standard library, known from its stub: `itertools.islice`.
  Stub(StubRef),
  /// An object of a class of the standard library (the [`Ty::Stub`] of the class), made by
  /// calling the class or declared by a stub: what it has is what the stub says. It is not in
  /// the store: what is set on it is not followed. The second field is what the class's type
  /// variables stand for, in order, as far as known (`str` and `Parameter` for a
  /// `MappingProxyType[str, Parameter]`): types a stub declares, never references to objects.
  StubInstance(StubRef, Vec<Ty>),
  /// What a function of the standard library made, when calling what it made is declared here
  /// (`functools.lru_cache(maxsize=32)`, `functools.wraps(function)`): the function, and the
  /// arguments it was given by position, as a tuple. Calling it with one argument does what
  /// the library declares (see `library::Maker`).
  Made(StubRef, Box<Ty>),
  /// What `staticmethod`, `classmethod` or `property` makes of a function: something a class
  /// holds that decides what reading the attribute gives.
  Descriptor(DescriptorKind, Box<Ty>),
  /// One of several types, depending on the path taken. Never empty, nested, or a single member;
  /// build with [`Ty::union`]. A union with [`Ty::External`] among its members is *lost*: see
  /// [`Ty::lost_objects`].
  Union(Members),
  /// A value nothing is known about, from outside what the checker follows: an unknown module,
  /// a stub that says `Any`, a parameter no call gives. It is no object the checker tracks, and
  /// nothing is reported of it. Shown as `Unknown`. (See the design page, "The evaluation
  /// model", for the other kinds of value that are not known.)
  External,
  /// Result of an expression that already produced a diagnostic; compatible with everything so
  /// one mistake is reported once.
  Error,
}

/// One attribute of a duck constraint.
#[derive(Debug, Clone, PartialEq)]
pub struct DuckAttr {
  pub ty: Ty,
  /// Read on every path through the function. An attribute read only on some paths is
  /// optional: a caller's object may lack it.
  pub required: bool,
}

/// Which function or class of the standard library a [`Ty::Stub`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StubRef {
  pub(crate) id: u32,
  pub name: std::sync::Arc<str>,
}

/// The setter or the deleter of a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Accessor {
  /// It has none: assigning or deleting the attribute raises `AttributeError` (3.3.2.2).
  Missing,
  Function(FuncId),
  /// It has one, which is not a function known here.
  Unseen,
}

impl Accessor {
  pub fn function(self) -> Option<FuncId> {
    match self {
      Accessor::Function(id) => Some(id),
      Accessor::Missing | Accessor::Unseen => None,
    }
  }
}

/// What a [`Ty::Descriptor`] does with the function it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DescriptorKind {
  /// `staticmethod`: the function itself, bound to nothing.
  Static,
  /// `classmethod`: the function bound to the class.
  Class,
  /// `property`: on an object, reading the attribute calls the function with the object,
  /// assigning it calls the setter, if it has one (`@name.setter`), and deleting it the
  /// deleter (`@name.deleter`): these functions.
  Property(Accessor, Accessor),
  /// `functools.cached_property`: on an object, the first read calls the function with the
  /// object and keeps what it gives in the object's `__dict__`; not a data descriptor, so what
  /// the object holds comes first, and assigning puts the value on the object.
  Cached,
}

/// Which part of a dict a [`Ty::View`] shows, or how an iterator goes through what it was made
/// from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewOf {
  Keys,
  Values,
  Items,
  /// An iterator (`iter`, `enumerate`, `zip`, `itertools.chain`) of a list, set or dict that
  /// may change before it is gone through: like a dict's view, it reads what that holds only
  /// when it is gone through (Library Reference, "Iterator Types"), so it gives what was added
  /// since it was made. What it was made from is the view's first field: the object, or for
  /// several (`zip`, `chain`) a tuple of them; one that nothing changes is there as an
  /// [`Ty::Iterable`] of what it gives.
  Iterator(IterOf),
}

/// How an iterator kept as a [`Ty::View`] goes through what it was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IterOf {
  /// The items of the one it was made from (`iter`, `reversed`).
  Elements,
  /// The items of each in turn (`itertools.chain`).
  Chained,
  /// A tuple of one item of each (`zip`).
  Zipped,
  /// A count paired with each item (`enumerate`).
  Enumerated,
}

impl IterOf {
  /// What going through `source` this way gives, each of what it goes through read by `load`.
  pub fn items(self, source: &Ty, load: &dyn Fn(&Ty) -> Ty) -> Ty {
    let items_of = |one: &Ty| match one {
      Ty::Union(members) => Ty::union(
        holding_something(members, load)
          .into_iter()
          .map(|member| load(member).iter_element()),
      ),
      one => load(one).iter_element(),
    };
    let several = |source: &Ty| match source {
      Ty::Tuple(sources) => sources.iter().map(items_of).collect(),
      one => vec![items_of(one)],
    };
    // Of those gone through in turn, one that holds nothing gives nothing, as a loop over it
    // runs no pass.
    let holds_nothing = |one: &Ty| load(one).holds_nothing();
    match self {
      IterOf::Elements => items_of(source),
      IterOf::Chained => match source {
        Ty::Tuple(sources) => Ty::union(
          sources
            .iter()
            .filter(|one| !holds_nothing(one))
            .map(items_of),
        ),
        one => items_of(one),
      },
      IterOf::Zipped => Ty::Tuple(several(source)),
      IterOf::Enumerated => Ty::Tuple(vec![Ty::Int(None), items_of(source)]),
    }
  }
}

impl ViewOf {
  /// Whether it shows part of a dict, rather than being an iterator.
  pub fn of_dict(self) -> bool {
    !matches!(self, ViewOf::Iterator(_))
  }

  /// What a view gives when gone through, made from `source`, each object read by `load`.
  pub fn read(self, source: &Ty, load: &dyn Fn(&Ty) -> Ty) -> Ty {
    match self {
      ViewOf::Iterator(of) => of.items(source, load),
      part => part.of(&load(source)),
    }
  }

  /// What a view of this part gives when gone through, for a dict that is `dict` now (or for
  /// an iterator, what it was made from, as it is held here).
  pub fn of(self, dict: &Ty) -> Ty {
    if let ViewOf::Iterator(of) = self {
      return of.items(dict, &|one: &Ty| one.clone());
    }
    // Followed key by key: the keys are those named, and the values what they hold.
    if let Some(entries) = dict.entries() {
      // Holding nothing, it gives nothing.
      if entries.is_empty() {
        return Ty::Never;
      }
      let keys = Ty::named_keys(entries.keys().cloned());
      let values = match entries.is_empty() {
        true => Ty::Never,
        false => Ty::union(entries.values().map(|entry| entry.value.clone())),
      };
      return match self {
        ViewOf::Keys => keys.read_element(),
        ViewOf::Values => values.read_element(),
        ViewOf::Items => Ty::Tuple(vec![keys.read_element(), values.read_element()]),
        ViewOf::Iterator(_) => unreachable!("an iterator is read above"),
      };
    }
    match (dict, self) {
      (Ty::Dict { key, .. }, ViewOf::Keys) => key.read_element(),
      (Ty::Dict { value, .. }, ViewOf::Values) => value.read_element(),
      (Ty::Dict { key, value, .. }, ViewOf::Items) => {
        Ty::Tuple(vec![key.read_element(), value.read_element()])
      }
      _ => Ty::External,
    }
  }
}

impl Ty {
  /// A `str` known to start with `start` and end with `end`: a plain `str` where neither is
  /// known.
  pub fn str_around(start: String, end: String) -> Ty {
    match start.is_empty() && end.is_empty() {
      true => Ty::Str(None),
      false => Ty::StrAround(std::rc::Rc::new(StrAround { start, end })),
    }
  }

  /// What is known of the text of a `str`: what it starts with, what it ends with, and
  /// whether that is all of it. `None` for a value that is not a `str`.
  pub fn str_ends(&self) -> Option<(&str, &str, bool)> {
    match self {
      Ty::Str(Some(text)) => Some((text, text, true)),
      Ty::Str(None) => Some(("", "", false)),
      Ty::StrAround(around) => Some((&around.start, &around.end, false)),
      _ => None,
    }
  }

  /// `a + b` of two strings: the text where both are known (up to `max` long), and otherwise
  /// what it starts and ends with, as far as that is known. `None` where either is not a
  /// `str`.
  pub fn str_concat(a: &Ty, b: &Ty, max: usize) -> Option<Ty> {
    let (a_start, a_end, a_whole) = a.str_ends()?;
    let (b_start, b_end, b_whole) = b.str_ends()?;
    let (start, end) = match (a_whole, b_whole) {
      (true, true) => {
        return Some(match a_start.len() + b_start.len() <= max {
          true => Ty::Str(Some(format!("{a_start}{b_start}").into())),
          false => Ty::Str(None),
        });
      }
      (true, false) => (format!("{a_start}{b_start}"), b_end.to_string()),
      (false, true) => (a_start.to_string(), format!("{a_end}{b_end}")),
      (false, false) => (a_start.to_string(), b_end.to_string()),
    };
    if start.len() > max || end.len() > max {
      return Some(Ty::Str(None));
    }
    Some(Ty::str_around(start, end))
  }

  /// Whether the value is fully known at check time.
  pub fn has_value(&self) -> bool {
    matches!(
      self,
      Ty::Int(Some(_)) | Ty::Float(Some(_)) | Ty::Str(Some(_)) | Ty::Bool(Some(_)) | Ty::None
    )
  }

  /// Forgets known values, keeping the shape: `Literal[1]` becomes `int`.
  pub fn deconst(&self) -> Ty {
    match self {
      Ty::Int(_) => Ty::Int(None),
      Ty::Float(_) => Ty::Float(None),
      Ty::Str(_) | Ty::StrAround(_) => Ty::Str(None),
      Ty::Bool(_) => Ty::Bool(None),
      Ty::Instance {
        class,
        name,
        attrs,
        partial,
      } => Ty::Instance {
        class: *class,
        partial: *partial,
        name: name.clone(),
        attrs: attrs
          .iter()
          .map(|(k, v)| (k.clone(), v.deconst()))
          .collect(),
      },
      Ty::Union(members) => Ty::union(members.iter().map(Ty::deconst)),
      Ty::Declared(inner) => Ty::Declared(Box::new(inner.deconst())),
      Ty::List(elem, items) => Ty::List(
        Box::new(elem.deconst()),
        items
          .as_ref()
          .map(|items| items.iter().map(Ty::deconst).collect()),
      ),
      Ty::Set(kind, elem, _) => Ty::Set(*kind, Box::new(elem.deconst()), None),
      Ty::TupleOf(elem) => Ty::TupleOf(Box::new(elem.deconst())),
      Ty::Tuple(items) => Ty::Tuple(items.iter().map(Ty::deconst).collect()),
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        let deconst = |entries: &Shared<Entries>| {
          Shared::new(
            entries
              .iter()
              .map(|(name, entry)| {
                let entry = Entry {
                  value: entry.value.deconst(),
                  present: entry.present,
                };
                (name.clone(), entry)
              })
              .collect(),
          )
        };
        Ty::Dict {
          key: Box::new(key.deconst()),
          value: Box::new(value.deconst()),
          entries: entries.as_ref().map(deconst),
          known: known.as_ref().map(deconst),
        }
      }
      other => other.clone(),
    }
  }

  /// What `bool(value)` is, when every value of this type agrees.
  pub fn truthiness(&self) -> Option<bool> {
    match self {
      Ty::Int(Some(value)) => Some(*value != 0),
      Ty::Float(Some(value)) => Some(*value != 0.0),
      Ty::Str(Some(value)) => Some(!value.is_empty()),
      Ty::Bool(value) => *value,
      Ty::None => Some(false),
      _ if self.is_coroutine() => Some(true),
      Ty::Function { .. } | Ty::Class { .. } | Ty::BoundMethod { .. } | Ty::Stub(_) => Some(true),
      Ty::Tuple(items) => Some(!items.is_empty()),
      Ty::Range(numbers) => Some(!numbers.is_empty()),
      // An instance may define `__bool__` or `__len__`; other collections change size.
      _ => None,
    }
  }

  /// The members of this union that may be truthy (or falsy, as `truth` says); the whole of
  /// it when none may be, as on a path that is never taken.
  pub fn part_that_may_be(&self, truth: bool) -> Ty {
    match self {
      Ty::Union(members)
        if members
          .iter()
          .any(|m| m.undeclared().0.truthiness() == Some(!truth)) =>
      {
        let kept: Vec<Ty> = members
          .iter()
          .filter(|m| m.undeclared().0.truthiness() != Some(!truth))
          .cloned()
          .collect();
        if kept.is_empty() {
          self.clone()
        } else {
          Ty::union(kept)
        }
      }
      other => other.clone(),
    }
  }

  /// Whether the value is `None`, when that is certain either way.
  pub fn is_none(&self) -> Option<bool> {
    match self {
      Ty::None => Some(true),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Bool(_)
      | Ty::Function { .. }
      | Ty::Class { .. }
      | Ty::Instance { .. }
      | Ty::Ref(_)
      | Ty::BoundMethod { .. }
      | Ty::List(..)
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Super { .. }
      | Ty::View(..)
      | Ty::Descriptor(..)
      | Ty::Made(..)
      | Ty::Stub(_)
      | Ty::StubInstance(..)
      | Ty::Range(_)
      | Ty::Module(_)
      | Ty::Namespace(_) => Some(false),
      Ty::Duck(_)
      | Ty::Callable { .. }
      | Ty::Iterable(_)
      | Ty::Iterator(_)
      | Ty::Declared(_)
      | Ty::Union(_)
      | Ty::Never
      | Ty::Absent
      | Ty::External
      | Ty::Error => None,
    }
  }

  /// Whether it is a coroutine, made by calling a coroutine function of the project: what it
  /// holds is known ([`Ty::Made`]), or not.
  pub fn is_coroutine(&self) -> bool {
    matches!(self.undeclared().0, Ty::Made(stub, _) | Ty::StubInstance(stub, _) if &*stub.name == COROUTINE)
  }

  /// The type of a value that is `self` on one path and `other` on another.
  pub fn join(&self, other: &Ty) -> Ty {
    if self == other {
      return self.clone();
    }
    // Two values of one kind, neither of them several or not known: what `Ty::union` makes
    // of the two, without copying them into it first and comparing them again.
    let single = |ty: &Ty| !matches!(ty, Ty::Union(_) | Ty::External | Ty::Error | Ty::Never);
    if single(self) && single(other) && self.same_kind(other) {
      return self.merge_different(other);
    }
    // With what is not known, it is not known either, but still names the objects it may be.
    Ty::union([self.clone(), other.clone()])
  }

  /// Joins the constraints two paths place on the same parameter. Differs from [`Ty::join`] in
  /// that a path which did not use the parameter makes the other path's attributes optional,
  /// rather than discarding them.
  pub fn join_constraint(&self, other: &Ty) -> Ty {
    match (self, other) {
      (Ty::External, Ty::Duck(attrs)) | (Ty::Duck(attrs), Ty::External) => Ty::Duck(
        attrs
          .iter()
          .map(|(name, attr)| {
            let attr = DuckAttr {
              ty: attr.ty.clone(),
              required: false,
            };
            (name.clone(), attr)
          })
          .collect(),
      ),
      _ => self.join(other),
    }
  }

  /// A list holding these items, in this order. Past [`MAX_ENTRIES`] of them, which they are
  /// is not followed.
  pub fn list_of(items: Vec<Ty>) -> Ty {
    let element = if items.is_empty() {
      Ty::Never
    } else {
      Ty::union(items.iter().cloned())
    };
    let items = Ty::trackable(&items).then(|| Shared::new(items));
    Ty::List(Box::new(element), items)
  }

  /// Whether a list's items are followed one by one: there are not too many.
  pub fn trackable(items: &[Ty]) -> bool {
    items.len() <= MAX_ENTRIES
  }

  /// The items of a list, in order, when they are known.
  pub fn items(&self) -> Option<&[Ty]> {
    match self {
      Ty::List(_, Some(items)) => Some(items),
      _ => None,
    }
  }

  /// A dict whose keys are `key` and values `value`, not known key by key.
  pub fn dict(key: Ty, value: Ty) -> Ty {
    Ty::Dict {
      key: Box::new(key),
      value: Box::new(value),
      entries: None,
      known: None,
    }
  }

  /// A dict holding these entries and no others. Past [`MAX_ENTRIES`] it is not followed key
  /// by key.
  pub fn dict_of(entries: Entries) -> Ty {
    let key = Ty::named_keys(entries.keys().cloned());
    let values: Vec<Ty> = entries.values().map(|entry| entry.value.clone()).collect();
    let value = if values.is_empty() {
      Ty::Never
    } else {
      Ty::union(values)
    };
    Ty::Dict {
      key: Box::new(key),
      value: Box::new(value),
      entries: (entries.len() <= MAX_ENTRIES).then(|| Shared::new(entries)),
      known: None,
    }
  }

  /// A set of `kind` holding these members and no others. Past [`MAX_ENTRIES`] which they are is not
  /// followed.
  pub fn set_of(kind: SetKind, members: Entries) -> Ty {
    let element = Ty::exact_strings(members.keys().cloned());
    let members = (members.len() <= MAX_ENTRIES).then(|| Shared::new(members));
    Ty::Set(kind, Box::new(element), members)
  }

  /// The members of a set, where those are all it may hold.
  pub fn members(&self) -> Option<&Entries> {
    match self {
      Ty::Set(_, _, Some(members)) => Some(members),
      _ => None,
    }
  }

  /// The entries of a dict known key by key.
  pub fn entries(&self) -> Option<&Entries> {
    match self {
      Ty::Dict {
        entries: Some(entries),
        ..
      } => Some(entries),
      _ => None,
    }
  }

  /// The keys of a dict that holds those named, and no others (`**kwargs`): each is a key of
  /// its own, where a union would widen two to `str`. Past [`MAX_NAMED_KEYS`] strings, they
  /// are `str`; classes are each named.
  pub fn named_keys<K: Into<Key>>(keys: impl IntoIterator<Item = K>) -> Ty {
    let mut named: Vec<Key> = Vec::new();
    for key in keys {
      let key = key.into();
      if !named.contains(&key) {
        named.push(key);
      }
    }
    let strings = named.iter().filter(|key| key.name().is_some()).count();
    if strings > MAX_NAMED_KEYS {
      let classes = named.iter().filter(|key| key.name().is_none()).map(Key::ty);
      return Ty::union(std::iter::once(Ty::Str(None)).chain(classes));
    }
    match named.len() {
      0 => Ty::Never,
      1 => named.pop().unwrap().ty(),
      _ => Ty::Union(named.iter().map(Key::ty).collect()),
    }
  }

  /// A string or class that is one of `names`, named one by one up to [`MAX_ENTRIES`] of them
  /// (more than [`Ty::named_keys`] does): the elements of a set of strings written out.
  pub fn exact_strings<K: Into<Key>>(names: impl IntoIterator<Item = K>) -> Ty {
    let mut named: Vec<Key> = Vec::new();
    for name in names {
      let name = name.into();
      if !named.contains(&name) {
        named.push(name);
      }
    }
    match named.len() {
      0 => Ty::Never,
      1 => named.pop().unwrap().ty(),
      count if count <= MAX_ENTRIES => Ty::Union(named.iter().map(Key::ty).collect()),
      _ => Ty::union(
        std::iter::once(Ty::Str(None))
          .chain(named.iter().filter(|key| key.name().is_none()).map(Key::ty)),
      ),
    }
  }

  /// The keys this may be, if it is one of a few known: the keys of a dict that names them.
  pub fn key_names(&self) -> Option<Vec<Key>> {
    match self {
      Ty::Never => Some(Vec::new()),
      Ty::Union(members) => members.iter().map(Key::of).collect(),
      key => Key::of(key).map(|key| vec![key]),
    }
  }

  /// The strings this may be, if it is one of a few strings known.
  pub fn key_strings(&self) -> Option<Vec<String>> {
    self
      .key_names()?
      .into_iter()
      .map(|key| key.name().map(str::to_string))
      .collect()
  }

  /// Whether a dict's entries are all under strings: names, as a namespace or `**kwargs` has.
  pub fn all_named(entries: &Entries) -> bool {
    entries.keys().all(|key| key.name().is_some())
  }

  /// Whether no two of a dict's keys may be one: then it holds exactly as many keys as are
  /// certainly there.
  pub fn distinct_keys(entries: &Entries) -> bool {
    let by_value = entries.keys().filter(|key| key.compares_by_value()).count();
    by_value == 0 || (by_value == 1 && entries.len() == 1)
  }

  /// Whether this is a dict followed key by key with an object among its keys.
  pub fn keyed_by_objects(&self) -> bool {
    self
      .entries()
      .or(self.members())
      .is_some_and(|entries| entries.keys().any(|key| matches!(key, Key::Object(..))))
  }

  /// Joins the keys of two dicts: those named on either path, if both name theirs.
  fn join_keys(&self, other: &Ty) -> Ty {
    match (self.key_names(), other.key_names()) {
      (Some(mine), Some(theirs)) => Ty::named_keys(mine.into_iter().chain(theirs)),
      _ => self.join(other),
    }
  }

  /// Builds a union, flattening nested unions and merging members of the same kind:
  /// `Literal[1] | Literal[2]` widens to `int`.
  pub fn union(members: impl IntoIterator<Item = Ty>) -> Ty {
    let mut merged: Vec<Ty> = Vec::new();
    let mut saw_never = false;
    let mut saw_unknown = false;
    let mut pending: Vec<Ty> = members.into_iter().collect();
    pending.reverse();
    // The objects among those merged so far, once there are many: an object is one of its own, and
    // looking for it among the others takes as long as there are others.
    const MANY: usize = 16;
    let mut objects: Option<crate::hash::HashSet<ObjectRef>> = None;
    while let Some(member) = pending.pop() {
      match member {
        Ty::Union(inner) => pending.extend(inner.into_iter().rev()),
        Ty::External | Ty::Error => saw_unknown = true,
        Ty::Never => saw_never = true,
        Ty::Ref(object) if merged.len() >= MANY => {
          let objects = objects.get_or_insert_with(|| {
            let object = |member: &Ty| match member {
              Ty::Ref(object) => Some(*object),
              _ => None,
            };
            merged.iter().filter_map(object).collect()
          });
          if objects.insert(object) {
            merged.push(Ty::Ref(object));
          }
        }
        // What `same_kind` says of an object, asked of each without going through every kind.
        Ty::Ref(object) => {
          if !merged.iter().any(|held| matches!(held, Ty::Ref(held) if *held == object)) {
            merged.push(Ty::Ref(object));
          }
        }
        member => match merged.iter_mut().find(|m| m.same_kind(&member)) {
          Some(existing) => *existing = existing.merge_same_kind(&member),
          None => merged.push(member),
        },
      }
    }
    // Strings of which only some text is known: one, starting and ending with what they all
    // do; a string, where nothing of that is left, or any string is among them.
    let arounds: Vec<std::rc::Rc<StrAround>> = merged
      .iter()
      .filter_map(|member| match member {
        Ty::StrAround(around) => Some(around.clone()),
        _ => None,
      })
      .collect();
    if arounds.len() > 1 || (!arounds.is_empty() && merged.contains(&Ty::Str(None))) {
      merged.retain(|member| !matches!(member, Ty::StrAround(_)));
      let start = arounds
        .iter()
        .map(|around| around.start.as_str())
        .reduce(common_start)
        .unwrap_or_default()
        .to_string();
      let end = arounds
        .iter()
        .map(|around| around.end.as_str())
        .reduce(common_end)
        .unwrap_or_default()
        .to_string();
      let joined = Ty::str_around(start, end);
      if !merged.contains(&Ty::Str(None)) {
        merged.push(joined);
      }
    }
    // More different strings than are kept apart, or any string at all among them: a string.
    let strings = merged
      .iter()
      .filter(|member| matches!(member, Ty::Str(Some(_))))
      .count();
    let any_string = merged.iter().any(|member| matches!(member, Ty::Str(None)));
    if strings > 1 && (strings > MAX_NAMED_KEYS || any_string) {
      merged.retain(|member| !matches!(member, Ty::Str(_) | Ty::StrAround(_)));
      merged.push(Ty::Str(None));
    }
    // Anything at all, unless it may be something the program's state is reached through: then
    // it is lost, still one of those or something else (see `Ty::lost`). One taken on trust
    // names it as well.
    if saw_unknown {
      // An attribute that may not be there at all is still that, whatever it may hold.
      return match merged.contains(&Ty::Absent) {
        true => Ty::Union(
          std::iter::once(Ty::Absent)
            .chain(reaching_among(merged))
            .chain([Ty::External])
            .collect(),
        ),
        false => Ty::lost(reaching_among(merged)),
      };
    }
    match merged.len() {
      0 if saw_never => Ty::Never,
      0 => Ty::External,
      1 => merged.pop().unwrap(),
      _ => Ty::Union(merged.into()),
    }
  }

  /// Whether two union members collapse into one.
  fn same_kind(&self, other: &Ty) -> bool {
    match (self, other) {
      (Ty::Instance { class: a, .. }, Ty::Instance { class: b, .. }) => a == b,
      // The same method of what may be the same object: one bound method, of the joined object.
      (
        Ty::BoundMethod { receiver, function },
        Ty::BoundMethod {
          receiver: other_receiver,
          function: other_function,
        },
      ) => function == other_function && receiver == other_receiver,
      // Two different objects stay two members; see `Heap::compact`.
      (Ty::Declared(_), _) | (_, Ty::Declared(_)) => self == other,
      // One function, made by different runs of its `def`: one, whose `__dict__` is not
      // known.
      (
        Ty::Function { id, params, ret, .. },
        Ty::Function {
          id: other_id,
          params: other_params,
          ret: other_ret,
          ..
        },
      ) => id == other_id && params == other_params && ret == other_ret,
      (Ty::Ref(_), _)
      | (Ty::Function { .. }, _)
      | (Ty::Class { .. }, _)
      | (Ty::BoundMethod { .. }, _) => self == other,
      (Ty::Tuple(a), Ty::Tuple(b)) => a.len() == b.len(),
      (Ty::TupleOf(_), Ty::TupleOf(_)) => true,
      // Objects of two stub classes, or two functions of the standard library, are two.
      (Ty::StubInstance(a, _), Ty::StubInstance(b, _)) => a == b,
      (Ty::Stub(_), _) => self == other,
      // Different strings stay apart, up to `MAX_NAMED_KEYS` of them (see `Ty::union`): a few
      // names, of attributes or keys, are what code often goes through one by one. Not where
      // the passes of a loop are joined, where a string still changing from one to the next
      // would keep the loop from settling (see `widening_strings`).
      (Ty::Str(Some(a)), Ty::Str(Some(b))) => a == b || WIDENING_STRINGS.with(|w| w.get()),
      // A `set` and a `frozenset` are two types (3.2.6).
      (Ty::Set(a, ..), Ty::Set(b, ..)) => a == b,
      _ => discriminant(self) == discriminant(other),
    }
  }

  fn merge_same_kind(&self, other: &Ty) -> Ty {
    if self == other {
      return self.clone();
    }
    self.merge_different(other)
  }

  /// [`Ty::merge_same_kind`], of two values known to differ.
  fn merge_different(&self, other: &Ty) -> Ty {
    match (self, other) {
      (Ty::Function { id, params, ret, .. }, Ty::Function { .. }) => Ty::Function {
        id: *id,
        params: params.clone(),
        ret: ret.clone(),
        dict: None,
      },
      (
        Ty::BoundMethod { receiver, function },
        Ty::BoundMethod {
          receiver: other, ..
        },
      ) => Ty::BoundMethod {
        receiver: Box::new(receiver.merge_same_kind(other)),
        function: function.clone(),
      },
      (
        Ty::Instance {
          class,
          name,
          attrs,
          partial,
        },
        Ty::Instance {
          attrs: other,
          partial: other_partial,
          ..
        },
      ) => {
        // An attribute set on only one path is what that path set, or not there at all. On a
        // side that may have attributes it does not list, it may be there all the same, with
        // a value not known.
        let mut merged = IndexMap::default();
        for (key, ty) in attrs {
          let joined = match other.get(key) {
            Some(other) => ty.join(other),
            None => Ty::union([ty.clone(), Ty::unlisted(*other_partial)]),
          };
          merged.insert(key.clone(), joined);
        }
        for (key, ty) in other {
          if !attrs.contains_key(key) {
            merged.insert(key.clone(), Ty::union([ty.clone(), Ty::unlisted(*partial)]));
          }
        }
        Ty::Instance {
          class: *class,
          name: name.clone(),
          partial: *partial || *other_partial,
          attrs: merged.into(),
        }
      }
      (
        Ty::Callable {
          params,
          keywords,
          ret,
        },
        Ty::Callable {
          params: other_params,
          keywords: other_keywords,
          ret: other_ret,
        },
      ) => {
        // Must work however it is called: with every keyword either call uses, and with no
        // fixed number of arguments when the calls disagree.
        let params = match (params, other_params) {
          (Some(a), Some(b)) if a.len() == b.len() => {
            Some(a.iter().zip(b).map(|(a, b)| a.join(b)).collect())
          }
          _ => None,
        };
        let mut keywords = keywords.clone();
        for keyword in other_keywords {
          if !keywords.contains(keyword) {
            keywords.push(keyword.clone());
          }
        }
        Ty::Callable {
          params,
          keywords,
          ret: Box::new(ret.join(other_ret)),
        }
      }
      (Ty::Iterable(a), Ty::Iterable(b)) => Ty::Iterable(Box::new(a.join_constraint(b))),
      // One class, its type variables standing for what they do on either path.
      (Ty::StubInstance(stub, a), Ty::StubInstance(_, b)) => Ty::StubInstance(
        stub.clone(),
        if a.len() == b.len() {
          a.iter().zip(b).map(|(a, b)| a.join(b)).collect()
        } else {
          Vec::new()
        },
      ),
      (Ty::Duck(a), Ty::Duck(b)) => {
        let mut merged = IndexMap::default();
        for (key, attr) in a {
          let attr = match b.get(key) {
            Some(other) => DuckAttr {
              ty: attr.ty.join(&other.ty),
              required: attr.required && other.required,
            },
            None => DuckAttr {
              ty: attr.ty.clone(),
              required: false,
            },
          };
          merged.insert(key.clone(), attr);
        }
        for (key, attr) in b {
          merged.entry(key.clone()).or_insert_with(|| DuckAttr {
            ty: attr.ty.clone(),
            required: false,
          });
        }
        Ty::Duck(merged)
      }
      (Ty::List(a, mine), Ty::List(b, theirs)) => {
        // The same number of items on both paths: each is either.
        let items = match (mine, theirs) {
          (Some(mine), Some(theirs)) if mine.len() == theirs.len() => Some(
            mine
              .iter()
              .zip(theirs.iter())
              .map(|(a, b)| a.join(b))
              .collect(),
          ),
          _ => None,
        };
        Ty::List(Box::new(a.join(b)), items)
      }
      (Ty::Set(kind, a, mine), Ty::Set(_, b, theirs)) => Ty::Set(
        *kind,
        Box::new(a.join_keys(b)),
        join_entries(mine.as_deref(), theirs.as_deref()),
      ),
      (Ty::TupleOf(a), Ty::TupleOf(b)) => Ty::TupleOf(Box::new(a.join(b))),
      // Two different ranges: numbers, but not known which.
      (Ty::Range(_), Ty::Range(_)) => Ty::Iterable(Box::new(Ty::Int(None))),
      // Either of two strings partly known: what both start and end with.
      (Ty::StrAround(a), Ty::StrAround(b)) => Ty::str_around(
        common_start(&a.start, &b.start).to_string(),
        common_end(&a.end, &b.end).to_string(),
      ),
      (Ty::Tuple(a), Ty::Tuple(b)) => Ty::Tuple(a.iter().zip(b).map(|(a, b)| a.join(b)).collect()),
      (
        Ty::Dict {
          key,
          value,
          entries,
          known,
        },
        Ty::Dict {
          key: k,
          value: v,
          entries: e,
          known: other_known,
        },
      ) => {
        let joined = join_entries(entries.as_deref(), e.as_deref());
        let known = match joined {
          Some(_) => None,
          None => join_known(
            (entries.as_deref(), known.as_deref()),
            (e.as_deref(), other_known.as_deref()),
          ),
        };
        Ty::Dict {
          key: Box::new(key.join_keys(k)),
          value: Box::new(value.join(v)),
          entries: joined,
          known,
        }
      }
      _ => self.deconst(),
    }
  }

  /// What something must meet to satisfy both `self` and `other`: the combination of two
  /// requirements placed on the same value along one path. (Compare [`Ty::join_constraint`],
  /// for requirements from different paths, where only what both paths need is required.)
  pub fn require_both(&self, other: &Ty) -> Ty {
    match (self, other) {
      (Ty::Never | Ty::External, requirement) | (requirement, Ty::Never | Ty::External) => {
        requirement.clone()
      }
      (Ty::Duck(a), Ty::Duck(b)) => {
        let mut both = a.clone();
        for (name, attr) in b {
          match both.get_mut(name) {
            Some(existing) => {
              existing.required |= attr.required;
              existing.ty = existing.ty.require_both(&attr.ty);
            }
            None => {
              both.insert(name.clone(), attr.clone());
            }
          }
        }
        Ty::Duck(both)
      }
      (Ty::Iterable(a), Ty::Iterable(b)) => Ty::Iterable(Box::new(a.require_both(b))),
      // However it is called, it must cope: the same as for calls on different paths.
      (Ty::Callable { .. }, Ty::Callable { .. }) => self.merge_same_kind(other),
      _ if self == other => self.clone(),
      // Requirements of different shapes; nothing definite can be said.
      _ => Ty::External,
    }
  }

  /// This parameter constraint, with the added requirement that the parameter can be iterated
  /// over and that each element meets `element`.
  pub fn requiring_elements(self, element: &Ty) -> Ty {
    let mut attrs = match self {
      Ty::External => IndexMap::default(),
      Ty::Duck(attrs) => attrs,
      // Something like `None | Protocol[...]`; left as it is.
      other => return other,
    };
    let entry = attrs.entry(ITER.to_string().into()).or_insert(DuckAttr {
      ty: Ty::Iterable(Box::new(Ty::Never)),
      required: true,
    });
    entry.required = true;
    let earlier = match &entry.ty {
      Ty::Iterable(earlier) => (**earlier).clone(),
      _ => Ty::Never,
    };
    entry.ty = Ty::Iterable(Box::new(earlier.require_both(element)));
    Ty::Duck(attrs)
  }

  /// The class of this instance, whether it is a reference to one or what one holds.
  pub fn instance_class(&self) -> Option<ClassId> {
    match self {
      Ty::Instance { class, .. }
      | Ty::Ref(ObjectRef {
        kind: ObjectKind::Instance(class),
        ..
      }) => Some(*class),
      _ => None,
    }
  }

  /// Whether this is a list, set or dict, by reference or as what one holds.
  pub fn is_collection(&self) -> bool {
    match self {
      Ty::List(_, _) | Ty::Set(..) | Ty::Dict { .. } => true,
      Ty::Ref(object) => !matches!(object.kind, ObjectKind::Instance(_)),
      _ => false,
    }
  }

  /// What this may be besides `None`, declared or not; `None` alone stays.
  pub fn without_none(&self) -> Ty {
    let is_none = |ty: &Ty| match ty {
      Ty::None => true,
      Ty::Declared(inner) => **inner == Ty::None,
      _ => false,
    };
    match self {
      Ty::Union(members) if members.iter().any(is_none) && !members.iter().all(is_none) => {
        Ty::union(members.iter().filter(|member| !is_none(member)).cloned())
      }
      other => other.clone(),
    }
  }

  /// This type marked as taken on trust from an annotation. An object is marked in the store
  /// instead, an unknown says nothing to be trusted, what a value may be is marked member by
  /// member, and what a library function made is marked in the arguments it holds.
  pub fn declared(self) -> Ty {
    match self {
      Ty::Ref(_) | Ty::External | Ty::Error | Ty::Never | Ty::Declared(_) | Ty::Made(..) => self,
      Ty::Union(members) => Ty::Union(members.into_iter().map(Ty::declared).collect()),
      other => Ty::Declared(Box::new(other)),
    }
  }

  /// [`Ty::declared`], and so for what it holds as a collection: a value a stub declares,
  /// all of which rests on it. (What an annotation of the project declares is made an object
  /// of the store instead; see `TyCheck::declared_value`.)
  pub fn declared_deep(self) -> Ty {
    match self {
      Ty::Union(members) => Ty::Union(members.into_iter().map(Ty::declared_deep).collect()),
      Ty::Tuple(items) => Ty::Tuple(items.into_iter().map(Ty::declared_deep).collect()).declared(),
      Ty::List(element, _) => Ty::List(Box::new(element.declared_deep()), None).declared(),
      Ty::Set(kind, element, _) => Ty::Set(kind, Box::new(element.declared_deep()), None).declared(),
      Ty::TupleOf(element) => Ty::TupleOf(Box::new(element.declared_deep())).declared(),
      Ty::Iterable(element) => Ty::Iterable(Box::new(element.declared_deep())).declared(),
      Ty::Iterator(element) => Ty::Iterator(Box::new(element.declared_deep())).declared(),
      Ty::Dict { key, value, .. } => Ty::Dict {
        key: Box::new(key.declared_deep()),
        value: Box::new(value.declared_deep()),
        entries: None,
        known: None,
      }
      .declared(),
      other => other.declared(),
    }
  }

  /// This type without the mark of being declared, and whether it had it.
  /// What an attribute holding this gives when read, on the paths where the read does not
  /// raise: this without [`Ty::Absent`]. `None` if it is certainly there.
  pub fn without_absent(&self) -> Option<Ty> {
    match self {
      Ty::Absent => Some(Ty::Never),
      Ty::Union(members) if members.contains(&Ty::Absent) => Some(Ty::union(
        members.iter().filter(|member| **member != Ty::Absent).cloned(),
      )),
      _ => None,
    }
  }

  /// What an object holds under a name it does not list: nothing, or, where it may have
  /// attributes it does not list (`partial`), nothing or something not known.
  pub fn unlisted(partial: bool) -> Ty {
    match partial {
      true => Ty::union([Ty::Absent, Ty::External]),
      false => Ty::Absent,
    }
  }

  /// Whether this, held by an attribute, says nothing of it: not known, there or not.
  pub fn says_nothing(&self) -> bool {
    match self {
      Ty::External => true,
      Ty::Union(members) => {
        members.len() == 2 && members.contains(&Ty::External) && members.contains(&Ty::Absent)
      }
      _ => false,
    }
  }

  pub fn undeclared(&self) -> (&Ty, bool) {
    match self {
      Ty::Declared(inner) => (inner, true),
      other => (other, false),
    }
  }

  /// A *lost* value: one the checker can no longer say exactly, which may be one of `known` or
  /// something else. Those are the values through which the program's state is reached (see
  /// [`Ty::reaches_state`]): an object, a function, whose call changes what its body changes, a
  /// class, or a tuple of them. What is done to the value may be done to each of them, so none
  /// of them is forgotten for being lost; nothing is reported of it, since it may be anything.
  /// It is the union of them and [`Ty::External`], which comes last. Without any, it is
  /// [`Ty::External`].
  pub fn lost(known: Vec<Ty>) -> Ty {
    debug_assert!(known.iter().all(Ty::reaches_state));
    if known.is_empty() {
      return Ty::External;
    }
    let mut members = known;
    members.push(Ty::External);
    Ty::Union(members.into())
  }

  /// Whether the state of the program is reached through this value: an object in the store, a
  /// function, a class or a module's namespace, or something that holds one (a bound method, a
  /// tuple, an iterator). Anything else is a value alone: whatever is done with it, nothing the
  /// checker follows changes.
  pub fn reaches_state(&self) -> bool {
    match self {
      Ty::Ref(_)
      | Ty::Function { .. }
      | Ty::Class { .. }
      | Ty::BoundMethod { .. }
      | Ty::Super { .. }
      | Ty::Namespace(_) => true,
      Ty::Union(items) => items.iter().any(Ty::reaches_state),
      Ty::Tuple(items) => items.iter().any(Ty::reaches_state),
      Ty::TupleOf(inner)
      | Ty::Iterable(inner)
      | Ty::Iterator(inner)
      | Ty::Declared(inner)
      | Ty::View(inner, _)
      | Ty::Descriptor(_, inner)
      | Ty::Made(_, inner) => inner.reaches_state(),
      _ => false,
    }
  }

  /// What a lost value may be that is known (see [`Ty::lost`]); `None` if it is not lost.
  pub fn lost_objects(&self) -> Option<&[Ty]> {
    match self {
      Ty::Union(members) if members.last() == Some(&Ty::External) => {
        Some(&members[..members.len() - 1])
      }
      _ => None,
    }
  }

  /// Whether this value is lost (see [`Ty::lost`]).
  pub fn is_lost(&self) -> bool {
    self.lost_objects().is_some()
  }

  /// Whether this value is an object in the store, or one of several, or a lost value that may
  /// be one of them: what is done to it is done to objects, not to the name holding it.
  pub fn is_objects(&self) -> bool {
    match self {
      Ty::Ref(_) => true,
      Ty::Union(members) => {
        let objects = self.lost_objects().unwrap_or(members);
        !objects.is_empty() && objects.iter().all(|member| matches!(member, Ty::Ref(_)))
      }
      _ => false,
    }
  }

  /// Which object in the store this value is, if it is one.
  pub fn object_ref(&self) -> Option<ObjectRef> {
    match self {
      Ty::Ref(object) => Some(*object),
      _ => None,
    }
  }

  /// Gives every reference to object `id` in this, all the way down, kind `kind`: for an object
  /// whose class was changed (`obj.__class__ = C`).
  pub(crate) fn rekind_object(&mut self, id: ObjId, kind: ObjectKind) {
    if let Ty::Ref(object) = self {
      if object.id == id {
        object.kind = kind;
      }
      return;
    }
    if let Ty::Super { receiver, .. } = self {
      receiver.rekind_object(id, kind);
    }
    if let Ty::Dict {
      entries: Some(entries),
      ..
    }
    | Ty::Set(_, _, Some(entries)) = self
      && entries.keys().any(|key| matches!(key, Key::Object(object, _) if object.id == id))
    {
      let held = std::mem::take(&mut **entries);
      **entries = held
        .into_iter()
        .map(|(key, entry)| match key {
          Key::Object(object, by_identity) if object.id == id => (Key::Object(ObjectRef { kind, id }, by_identity), entry),
          key => (key, entry),
        })
        .collect();
    }
    for child in self.children_mut() {
      child.rekind_object(id, kind);
    }
  }

  /// The types directly inside this one.
  /// Gives every object this refers to, all the way down, the name `rename` gives its own: for
  /// a call taken again from what it did before, whose objects are new each time.
  pub(crate) fn rename_objects(&mut self, rename: &dyn Fn(ObjId) -> ObjId) {
    if let Ty::Ref(object) = self {
      object.id = rename(object.id);
      return;
    }
    if let Ty::Super { receiver, .. } = self {
      receiver.rename_objects(rename);
    }
    if let Ty::Function {
      dict: Some(dict), ..
    } = self
    {
      dict.id = rename(dict.id);
    }
    if let Ty::Dict {
      entries: Some(entries),
      ..
    }
    | Ty::Set(_, _, Some(entries)) = self
      && entries.keys().any(|key| matches!(key, Key::Object(..)))
    {
      let held = std::mem::take(&mut **entries);
      **entries = held
        .into_iter()
        .map(|(key, entry)| match key {
          Key::Object(object, by_identity) => (
            Key::Object(
              ObjectRef {
                kind: object.kind,
                id: rename(object.id),
              },
              by_identity,
            ),
            entry,
          ),
          key => (key, entry),
        })
        .collect();
    }
    for child in self.children_mut() {
      child.rename_objects(rename);
    }
  }

  /// Whether any union in this type, where [`Ty::children_mut`] goes, has two or more objects
  /// of one kind among its members: what `Heap::compact` folds. A dict keyed by objects is not
  /// looked at under its keys, as there.
  pub(crate) fn has_objects_to_fold(&self) -> bool {
    fn any<'a>(mut items: impl Iterator<Item = &'a Ty>) -> bool {
      items.any(Ty::has_objects_to_fold)
    }
    match self {
      Ty::Union(items) => {
        let mut kinds: Vec<ObjectKind> = Vec::new();
        for item in items {
          if let Ty::Ref(object) = item {
            if kinds.contains(&object.kind) {
              return true;
            }
            kinds.push(object.kind);
          }
        }
        any(items.iter())
      }
      Ty::Instance { attrs, .. } => any(attrs.values()),
      Ty::Tuple(items) => any(items.iter()),
      Ty::List(elem, items) => {
        elem.has_objects_to_fold() || items.as_ref().is_some_and(|items| any(items.iter()))
      }
      Ty::Set(_, elem, _)
      | Ty::TupleOf(elem)
      | Ty::Iterable(elem)
      | Ty::Iterator(elem)
      | Ty::Declared(elem)
      | Ty::View(elem, _)
      | Ty::Descriptor(_, elem)
      | Ty::Made(_, elem) => elem.has_objects_to_fold(),
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        (!self.keyed_by_objects() && key.has_objects_to_fold())
          || value.has_objects_to_fold()
          || entries
            .iter()
            .chain(known)
            .any(|entries| any(entries.values().map(|entry| &entry.value)))
      }
      Ty::BoundMethod { receiver, .. } => receiver.has_objects_to_fold(),
      _ => false,
    }
  }

  /// The types this one is made of, as [`Ty::has_objects_to_fold`] goes through them: the two
  /// are to be kept alike.
  pub(crate) fn children_mut(&mut self) -> Vec<&mut Ty> {
    match self {
      Ty::Instance { attrs, .. } => attrs.values_mut().collect(),
      Ty::Union(items) => items.make_mut().iter_mut().collect(),
      Ty::Tuple(items) => items.iter_mut().collect(),
      Ty::List(elem, items) => {
        let mut children = vec![&mut **elem];
        if let Some(items) = items {
          children.extend(items.iter_mut());
        }
        children
      }
      Ty::Set(_, elem, _)
      | Ty::TupleOf(elem)
      | Ty::Iterable(elem)
      | Ty::Iterator(elem)
      | Ty::Declared(elem)
      | Ty::View(elem, _)
      | Ty::Descriptor(_, elem)
      | Ty::Made(_, elem) => {
        vec![&mut **elem]
      }
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        let mut children = vec![&mut **key, &mut **value];
        for entries in entries.iter_mut().chain(known) {
          children.extend(entries.values_mut().map(|entry| &mut entry.value));
        }
        children
      }
      Ty::BoundMethod { receiver, .. } => vec![&mut **receiver],
      _ => Vec::new(),
    }
  }

  /// Collects every object this type refers to directly: not those the objects themselves hold,
  /// for which see `Heap::reachable`.
  pub fn objects(&self, found: &mut Vec<ObjectRef>) {
    self.objects_with(found, true);
  }

  /// The objects this type refers to as [`Ty::objects`] finds them, but for the `__dict__`s of
  /// the functions in it: those are reached through the functions alone, never as something
  /// a value holds, so that a value that no longer says which run of a `def` made a function
  /// (see `Ty::Function`) still names all it holds.
  pub fn held_objects(&self, found: &mut Vec<ObjectRef>) {
    self.objects_with(found, false);
  }

  fn objects_with(&self, found: &mut Vec<ObjectRef>, dicts: bool) {
    found.extend(self.object_ref());
    match self {
      Ty::Function {
        dict: Some(dict), ..
      } if dicts => found.push(*dict),
      Ty::Instance { attrs, .. } => attrs.values().for_each(|ty| ty.objects_with(found, dicts)),
      Ty::Union(items) => items.iter().for_each(|ty| ty.objects_with(found, dicts)),
      Ty::Tuple(items) => items.iter().for_each(|ty| ty.objects_with(found, dicts)),
      Ty::List(elem, items) => {
        elem.objects_with(found, dicts);
        for item in items.iter().flat_map(|items| items.iter()) {
          item.objects_with(found, dicts);
        }
      }
      Ty::Set(_, elem, _)
      | Ty::TupleOf(elem)
      | Ty::Iterable(elem)
      | Ty::Iterator(elem)
      | Ty::Declared(elem)
      | Ty::View(elem, _)
      | Ty::Descriptor(_, elem)
      | Ty::Made(_, elem) => elem.objects_with(found, dicts),
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        key.objects_with(found, dicts);
        value.objects_with(found, dicts);
        for (key, entry) in entries.iter().chain(known).flat_map(|entries| entries.iter()) {
          if let Key::Object(object, _) = key {
            found.push(*object);
          }
          entry.value.objects_with(found, dicts);
        }
      }
      Ty::BoundMethod { receiver, .. } | Ty::Super { receiver, .. } => receiver.objects_with(found, dicts),
      _ => {}
    }
  }

  /// Collects every module namespace in this type, including those inside other values.
  pub fn namespaces(&self, found: &mut Vec<String>) {
    match self {
      Ty::Namespace(name) => found.push(name.to_string()),
      Ty::BoundMethod { receiver, function } => {
        function.namespaces(found);
        receiver.namespaces(found);
      }
      Ty::Instance { attrs, .. } => attrs.values().for_each(|ty| ty.namespaces(found)),
      Ty::Union(items) => items.iter().for_each(|ty| ty.namespaces(found)),
      Ty::Tuple(items) => items.iter().for_each(|ty| ty.namespaces(found)),
      Ty::List(elem, items) => {
        elem.namespaces(found);
        for item in items.iter().flat_map(|items| items.iter()) {
          item.namespaces(found);
        }
      }
      Ty::Set(_, elem, _)
      | Ty::TupleOf(elem)
      | Ty::Iterable(elem)
      | Ty::Iterator(elem)
      | Ty::Declared(elem)
      | Ty::View(elem, _)
      | Ty::Descriptor(_, elem)
      | Ty::Made(_, elem) => elem.namespaces(found),
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        key.namespaces(found);
        value.namespaces(found);
        for entry in entries.iter().chain(known).flat_map(|entries| entries.values()) {
          entry.value.namespaces(found);
        }
      }
      _ => {}
    }
  }

  /// Whether this type refers to any object in the store besides the `__dict__`s of the
  /// functions in it, which a function keeps wherever it is held, as a class's methods are.
  pub fn holds_objects(&self) -> bool {
    let mut objects = Vec::new();
    self.held_objects(&mut objects);
    !objects.is_empty()
  }

  /// Collects every function in this type, including those inside other values.
  pub fn functions(&self, found: &mut Vec<FuncId>) {
    match self {
      Ty::Function { id, .. } => found.push(*id),
      Ty::BoundMethod { receiver, function } => {
        function.functions(found);
        receiver.functions(found);
      }
      Ty::Instance { attrs, .. } => attrs.values().for_each(|ty| ty.functions(found)),
      Ty::Union(items) => items.iter().for_each(|ty| ty.functions(found)),
      Ty::Tuple(items) => items.iter().for_each(|ty| ty.functions(found)),
      Ty::List(elem, items) => {
        elem.functions(found);
        for item in items.iter().flat_map(|items| items.iter()) {
          item.functions(found);
        }
      }
      Ty::Set(_, elem, _)
      | Ty::TupleOf(elem)
      | Ty::Iterable(elem)
      | Ty::Iterator(elem)
      | Ty::Declared(elem)
      | Ty::View(elem, _)
      | Ty::Descriptor(_, elem)
      | Ty::Made(_, elem) => elem.functions(found),
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        key.functions(found);
        value.functions(found);
        for entry in entries.iter().chain(known).flat_map(|entries| entries.values()) {
          entry.value.functions(found);
        }
      }
      _ => {}
    }
  }

  /// Collects every class in this type, including those inside other values, but not those that
  /// an object of the project has as attributes.
  pub fn classes(&self, found: &mut Vec<ClassId>) {
    match self {
      Ty::Class { id, .. } => found.push(*id),
      Ty::Union(items) => items.iter().for_each(|ty| ty.classes(found)),
      Ty::Tuple(items) => items.iter().for_each(|ty| ty.classes(found)),
      // A class method: its class is what it is handed when it is called.
      Ty::BoundMethod { receiver, .. } => receiver.classes(found),
      Ty::List(elem, items) => {
        elem.classes(found);
        items.iter().flat_map(|items| items.iter()).for_each(|item| item.classes(found));
      }
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        key.classes(found);
        value.classes(found);
        let entries = entries.iter().chain(known).flat_map(|entries| entries.values());
        entries.for_each(|entry| entry.value.classes(found));
      }
      Ty::Set(_, elem, _)
      | Ty::TupleOf(elem)
      | Ty::Iterable(elem)
      | Ty::Iterator(elem)
      | Ty::Declared(elem)
      | Ty::View(elem, _)
      | Ty::Made(_, elem) => elem.classes(found),
      _ => {}
    }
  }

  /// Whether any function in this type, including those inside other values, is one `wanted`
  /// says yes to: [`Ty::functions`], stopping at the first.
  pub fn any_function(&self, wanted: &dyn Fn(FuncId) -> bool) -> bool {
    match self {
      Ty::Function { id, .. } => wanted(*id),
      Ty::BoundMethod { receiver, function } => {
        function.any_function(wanted) || receiver.any_function(wanted)
      }
      Ty::Instance { attrs, .. } => attrs.values().any(|ty| ty.any_function(wanted)),
      Ty::Union(items) => items.iter().any(|ty| ty.any_function(wanted)),
      Ty::Tuple(items) => items.iter().any(|ty| ty.any_function(wanted)),
      Ty::List(elem, items) => {
        elem.any_function(wanted)
          || items
            .iter()
            .flat_map(|items| items.iter())
            .any(|item| item.any_function(wanted))
      }
      Ty::Set(_, elem, _)
      | Ty::TupleOf(elem)
      | Ty::Iterable(elem)
      | Ty::Iterator(elem)
      | Ty::Declared(elem)
      | Ty::View(elem, _)
      | Ty::Descriptor(_, elem)
      | Ty::Made(_, elem) => elem.any_function(wanted),
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        key.any_function(wanted)
          || value.any_function(wanted)
          || entries
            .iter()
            .chain(known)
            .flat_map(|entries| entries.values())
            .any(|entry| entry.value.any_function(wanted))
      }
      _ => false,
    }
  }

  /// This type without what is specific to the present moment: the value, and for `None` the
  /// type too, since a variable that is `None` now is usually assigned something later.
  pub fn forgotten(&self) -> Ty {
    match self {
      Ty::None => Ty::External,
      ty => ty.deconst(),
    }
  }

  /// Whether this type is made of more than `limit` types. A tuple is held by copy, so one that
  /// holds another twice is twice its size; a few such steps and it is too large to work with.
  pub fn exceeds(&self, limit: usize) -> bool {
    fn count(ty: &Ty, left: &mut usize) -> bool {
      if *left == 0 {
        return false;
      }
      *left -= 1;
      match ty {
        Ty::Instance { attrs, .. } => attrs.values().all(|ty| count(ty, left)),
        Ty::Union(items) => items.iter().all(|ty| count(ty, left)),
        Ty::Tuple(items) => items.iter().all(|ty| count(ty, left)),
        Ty::List(elem, items) => {
          count(elem, left)
            && items
              .iter()
              .flat_map(|items| items.iter())
              .all(|item| count(item, left))
        }
        Ty::Set(_, elem, _)
        | Ty::TupleOf(elem)
        | Ty::Iterable(elem)
        | Ty::Iterator(elem)
        | Ty::Declared(elem)
        | Ty::View(elem, _)
        | Ty::Descriptor(_, elem)
      | Ty::Made(_, elem) => count(elem, left),
        Ty::Dict {
          key,
          value,
          entries,
          known,
        } => {
          count(key, left)
            && count(value, left)
            && entries
              .iter()
              .chain(known)
              .flat_map(|entries| entries.values())
              .all(|entry| count(&entry.value, left))
        }
        Ty::BoundMethod { receiver, .. } => count(receiver, left),
        _ => true,
      }
    }
    let mut left = limit;
    !count(self, &mut left)
  }

  /// This collection with nothing in it, as it is on a path where it was found to be empty.
  /// Anything but a list, set or dict is unchanged.
  pub fn emptied(&self) -> Ty {
    match self {
      Ty::List(_, _) => Ty::list_of(Vec::new()),
      Ty::Set(kind, ..) => Ty::set_of(*kind, Entries::default()),
      Ty::Dict { .. } => Ty::dict_of(Entries::default()),
      other => other.clone(),
    }
  }

  /// Gives up on what this object holds: an instance becomes `Unknown`, and a collection keeps
  /// its kind but may contain anything.
  pub fn forget_contents(&mut self) {
    match self {
      Ty::Instance { .. } => *self = Ty::External,
      Ty::List(elem, items) => {
        **elem = Ty::External;
        *items = None;
      }
      Ty::Set(_, elem, members) => {
        **elem = Ty::External;
        *members = None;
      }
      Ty::Dict {
        key,
        value,
        entries,
        known,
      } => {
        **key = Ty::External;
        **value = Ty::External;
        *entries = None;
        *known = None;
      }
      _ => {}
    }
  }

  /// Whether whatever `other`, a collection, may hold that the program's state is reached
  /// through (see [`Ty::reaches_state`]), this one is known to hold, too: `is` says whether an
  /// item this one may hold is, or may stand for, one of the other's.
  pub fn names_all_in(&self, other: &Ty, is: &dyn Fn(&Ty, &Ty) -> bool) -> bool {
    let names = |mine: &Ty, theirs: &Ty| {
      let members = |ty: &'_ Ty| match ty {
        Ty::Union(members) => members.to_vec(),
        one => vec![one.clone()],
      };
      !theirs.reaches_state() || {
        let mine = members(mine);
        reaching_among(members(theirs))
          .iter()
          .all(|one| mine.iter().any(|held| is(held, one)))
      }
    };
    match (self, other) {
      (Ty::List(mine, _), Ty::List(theirs, _)) | (Ty::Set(_, mine, _), Ty::Set(_, theirs, _)) => {
        names(mine, theirs)
      }
      (
        Ty::Dict { key, value, .. },
        Ty::Dict {
          key: keys,
          value: values,
          ..
        },
      ) => names(key, keys) && names(value, values),
      _ => false,
    }
  }

  /// The union of this, itself one, and [`Ty::External`]: what of it names nothing the program's
  /// state is reached through is dropped (see [`Ty::lost`]), and the rest is not compared again.
  pub fn or_anything(&self) -> Ty {
    match self {
      Ty::Union(members) if !members.contains(&Ty::Absent) => {
        let mut reaching = Vec::with_capacity(members.len() + 1);
        reaching.extend(members.iter().filter(|member| member.reaches_state()).cloned());
        if reaching.iter().any(|member| matches!(member, Ty::Declared(_) | Ty::Union(_))) {
          reaching = reaching_among(reaching);
        }
        Ty::lost(reaching)
      }
      Ty::Ref(_) => Ty::lost(vec![self.clone()]),
      _ => Ty::union([self.clone(), Ty::External]),
    }
  }

  /// This collection, which may hold anything besides what it is known to, and what `other`, a
  /// collection of the same kind, does; `None` for anything else.
  pub fn holding_anything(&self, other: Option<&Ty>) -> Option<Ty> {
    let with = |mine: &Ty, theirs: Option<&Ty>| {
      Box::new(match theirs {
        Some(theirs) => Ty::union([mine.clone(), theirs.clone(), Ty::External]),
        None => mine.or_anything(),
      })
    };
    match self {
      Ty::List(elem, _) => {
        let theirs = match other {
          Some(Ty::List(elem, _)) => Some(&**elem),
          _ => None,
        };
        Some(Ty::List(with(elem, theirs), None))
      }
      Ty::Set(kind, elem, _) => {
        let theirs = match other {
          Some(Ty::Set(_, elem, _)) => Some(&**elem),
          _ => None,
        };
        Some(Ty::Set(*kind, with(elem, theirs), None))
      }
      Ty::Dict { key, value, .. } => {
        let (keys, values) = match other {
          Some(Ty::Dict { key, value, .. }) => (Some(&**key), Some(&**value)),
          _ => (None, None),
        };
        Some(Ty::Dict {
          key: with(key, keys),
          value: with(value, values),
          entries: None,
          known: None,
        })
      }
      _ => None,
    }
  }

  /// This member of a union as it is, out of any [`Ty::Declared`] that held it.
  pub fn undeclared_member(&self) -> Ty {
    match self {
      Ty::Declared(inner) => inner.undeclared_member(),
      other => other.clone(),
    }
  }

  /// The type read out of a collection whose element type is `self`.
  pub fn read_element(&self) -> Ty {
    match self {
      // We may simply not have seen what was put in (through an alias, say).
      Ty::Never => Ty::External,
      elem => elem.clone(),
    }
  }

  /// Whether this is a collection certainly empty: going through it gives nothing (8.3), and
  /// taking an item out of it raises.
  pub fn holds_nothing(&self) -> bool {
    match self {
      Ty::Tuple(items) => items.is_empty(),
      Ty::Range(numbers) => numbers.is_empty(),
      Ty::List(elements, _) | Ty::Set(_, elements, _) => **elements == Ty::Never,
      Ty::Dict { key, .. } => **key == Ty::Never,
      _ => false,
    }
  }

  /// The type of each item when iterating over a value of this type.
  pub fn iter_element(&self) -> Ty {
    match self {
      Ty::List(elem, _) | Ty::Set(_, elem, _) | Ty::Iterable(elem) | Ty::Iterator(elem) => elem.read_element(),
      Ty::TupleOf(elem) => (**elem).clone(),
      Ty::Dict { .. } => ViewOf::Keys.of(self),
      Ty::Tuple(items) => Ty::union(items.iter().cloned()),
      Ty::Range(numbers) => Ty::union(numbers.iter().map(|number| Ty::Int(Some(*number)))),
      Ty::Str(_) | Ty::StrAround(_) => Ty::Str(None),
      Ty::Union(members) => Ty::union(
        holding_something(members, &Ty::clone)
          .into_iter()
          .map(Ty::iter_element),
      ),
      _ => Ty::External,
    }
  }

  /// How many items unpacking a value of this type gives, where that is known.
  pub fn unpacked_len(&self) -> Option<usize> {
    match self {
      Ty::Tuple(items) => Some(items.len()),
      Ty::List(_, Some(items)) => Some(items.len()),
      Ty::Range(numbers) => Some(numbers.len()),
      held => held.holds_nothing().then_some(0),
    }
  }

  /// The types of `count` names unpacked from a value of this type.
  pub fn unpack(&self, count: usize) -> Vec<Ty> {
    match self {
      Ty::Tuple(items) if items.len() == count => items.clone(),
      // A list whose items are known, as many as there are names: each its own.
      Ty::List(_, Some(items)) if items.len() == count => (**items).clone(),
      Ty::Range(numbers) if numbers.len() == count => numbers
        .iter()
        .map(|number| Ty::Int(Some(*number)))
        .collect(),
      Ty::Str(Some(text)) if text.chars().count() == count => text
        .chars()
        .map(|one| Ty::Str(Some(one.to_string().into())))
        .collect(),
      Ty::Tuple(_) | Ty::Range(_) => vec![Ty::External; count],
      _ => vec![self.iter_element(); count],
    }
  }
}

impl fmt::Display for Ty {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Ty::Int(Some(value)) => write!(f, "Literal[{value}]"),
      Ty::Int(None) => write!(f, "int"),
      Ty::Float(Some(value)) => write!(f, "Literal[{value:?}]"),
      Ty::Float(None) => write!(f, "float"),
      Ty::Str(Some(value)) => write!(f, "Literal[{value:?}]"),
      Ty::Str(None) | Ty::StrAround(_) => write!(f, "str"),
      Ty::Bool(Some(true)) => write!(f, "Literal[True]"),
      Ty::Bool(Some(false)) => write!(f, "Literal[False]"),
      Ty::Bool(None) => write!(f, "bool"),
      Ty::None => write!(f, "None"),
      // As Python names them.
      _ if self.is_coroutine() => write!(f, "coroutine"),
      Ty::StubInstance(stub, _) if &*stub.name == "types.AsyncGeneratorType" => write!(f, "async_generator"),
      Ty::Made(stub, _) => write!(f, "what {} made", stub.name),
      Ty::Absent => write!(f, "<unset>"),
      Ty::Function { params, ret, .. } => {
        write!(f, "(")?;
        for (i, (name, ty)) in params.iter().enumerate() {
          if i > 0 {
            write!(f, ", ")?;
          }
          write!(f, "{name}: {ty}")?;
        }
        write!(f, ") -> {}", **ret)
      }
      Ty::BoundMethod { function, .. } => match &**function {
        // The receiver fills the first parameter.
        Ty::Function { id, params, ret, .. } => {
          let bound = Ty::Function {
            id: *id,
            params: params.iter().skip(1).cloned().collect(),
            ret: ret.clone(),
            dict: None,
          };
          write!(f, "{bound}")
        }
        other => write!(f, "{other}"),
      },
      Ty::List(elem, _) => write!(f, "list[{elem}]"),
      Ty::Set(kind, elem, _) => write!(f, "{}[{elem}]", kind.name()),
      Ty::Dict { key, value, .. } => write!(f, "dict[{key}, {value}]"),
      Ty::Tuple(items) => {
        write!(f, "tuple[")?;
        for (i, item) in items.iter().enumerate() {
          if i > 0 {
            write!(f, ", ")?;
          }
          write!(f, "{item}")?;
        }
        if items.is_empty() {
          write!(f, "()")?;
        }
        write!(f, "]")
      }
      Ty::TupleOf(elem) => write!(f, "tuple[{elem}, ...]"),
      Ty::Never => write!(f, "Never"),
      Ty::Declared(inner) => write!(f, "{inner}"),
      Ty::Descriptor(kind, function) => {
        let name = match kind {
          DescriptorKind::Static => "staticmethod",
          DescriptorKind::Class => "classmethod",
          DescriptorKind::Property(..) => "property",
          DescriptorKind::Cached => "functools.cached_property",
        };
        write!(f, "{name}[{function}]")
      }
      // An iterator is shown as one is, whatever it is made from.
      Ty::View(source, ViewOf::Iterator(of)) => match of.items(source, &|one: &Ty| one.clone()) {
        Ty::Never => write!(f, "Iterator[Unknown]"),
        element => write!(f, "Iterator[{element}]"),
      },
      Ty::View(dict, part) => {
        let name = match part {
          ViewOf::Keys => "dict_keys",
          ViewOf::Values => "dict_values",
          ViewOf::Items => "dict_items",
          ViewOf::Iterator(_) => unreachable!("an iterator is shown above"),
        };
        match part.of(dict) {
          Ty::Never => write!(f, "{name}[Unknown]"),
          element => write!(f, "{name}[{element}]"),
        }
      }
      Ty::Module(name) => write!(f, "module[{name}]"),
      Ty::Namespace(name) => write!(f, "namespace[{name}]"),
      Ty::Stub(stub) => write!(f, "stub[{}]", stub.name),
      Ty::StubInstance(stub, arguments) => {
        write!(f, "{}", stub.name)?;
        if arguments.iter().any(|argument| *argument != Ty::External) {
          write!(f, "[")?;
          for (i, argument) in arguments.iter().enumerate() {
            if i > 0 {
              write!(f, ", ")?;
            }
            write!(f, "{argument}")?;
          }
          write!(f, "]")?;
        }
        Ok(())
      }
      Ty::Super { .. } => write!(f, "super"),
      Ty::Class { name, .. } => write!(f, "type[{name}]"),
      Ty::Instance { name, .. } => write!(f, "{name}"),
      // Shown through the store; see `Scope::detach`.
      Ty::Ref(_) => write!(f, "object"),
      Ty::Callable {
        params,
        keywords,
        ret,
      } => {
        let mut args: Vec<String> = match params {
          Some(params) => params.iter().map(Ty::to_string).collect(),
          None => vec!["...".to_string()],
        };
        args.extend(keywords.iter().map(|keyword| format!("{keyword}=...")));
        match (params, keywords.is_empty()) {
          (None, true) => write!(f, "Callable[..., {ret}]"),
          _ => write!(f, "Callable[[{}], {ret}]", args.join(", ")),
        }
      }
      Ty::Range(_) => write!(f, "range"),
      Ty::Iterable(element) => match &**element {
        Ty::Never => write!(f, "Iterable[Unknown]"),
        element => write!(f, "Iterable[{element}]"),
      },
      Ty::Iterator(element) => match &**element {
        Ty::Never => write!(f, "Iterator[Unknown]"),
        element => write!(f, "Iterator[{element}]"),
      },
      // Something that only has to be callable, or iterable, reads better as that.
      Ty::Duck(attrs)
        if attrs.len() == 1
          && attrs
            .first()
            .is_some_and(|(name, attr)| attr.required && (name == CALL || name == ITER)) =>
      {
        write!(f, "{}", attrs[0].ty)
      }
      Ty::Duck(attrs) => {
        write!(f, "Protocol[")?;
        for (i, (name, attr)) in attrs.iter().enumerate() {
          if i > 0 {
            write!(f, ", ")?;
          }
          write!(f, "{name}")?;
          if !attr.required {
            write!(f, "?")?;
          }
          if attr.ty != Ty::External {
            write!(f, ": {}", attr.ty)?;
          }
        }
        write!(f, "]")
      }
      // Lost, it may be anything.
      lost if lost.is_lost() => write!(f, "Unknown"),
      Ty::Union(members) => {
        for (i, member) in members.iter().enumerate() {
          if i > 0 {
            write!(f, " | ")?;
          }
          write!(f, "{member}")?;
        }
        Ok(())
      }
      Ty::External => write!(f, "Unknown"),
      Ty::Error => write!(f, "Error"),
    }
  }
}

/// The entries of a dict that holds `a` on one path and `b` on another: a key only one has
/// may not be there.
fn join_entries(a: Option<&Entries>, b: Option<&Entries>) -> Option<Shared<Entries>> {
  let (a, b) = (a?, b?);
  // Joining the passes of a loop, an object only one has may be one the loop makes each time
  // round, a new key each pass: the dict is no longer followed key by key, and the loop settles.
  let one_sided = |a: &Entries, b: &Entries| {
    a.keys()
      .any(|key| matches!(key, Key::Object(..)) && !b.contains_key(key))
  };
  if WIDENING_STRINGS.with(|w| w.get()) && (one_sided(a, b) || one_sided(b, a)) {
    return None;
  }
  let mut joined = Entries::default();
  for (name, entry) in a {
    let entry = match b.get(name) {
      Some(other) => Entry {
        value: entry.value.join(&other.value),
        present: entry.present && other.present,
      },
      None => Entry {
        value: entry.value.clone(),
        present: false,
      },
    };
    joined.insert(name.clone(), entry);
  }
  for (name, entry) in b {
    if !a.contains_key(name) {
      let entry = Entry {
        value: entry.value.clone(),
        present: false,
      };
      joined.insert(name.clone(), entry);
    }
  }
  (joined.len() <= MAX_ENTRIES).then(|| Shared::new(joined))
}

/// What a dict is known to hold that is `a` on one path and `b` on another, each what it holds
/// key by key and else what it is still known to, where on one at least it may hold other keys
/// too. Of a key only one says anything of, something is known only where the other holds no
/// keys but its own: the key is not there.
fn join_known(
  a: (Option<&Entries>, Option<&Entries>),
  b: (Option<&Entries>, Option<&Entries>),
) -> Option<Shared<Entries>> {
  let (held_a, held_b) = (a.0.or(a.1)?, b.0.or(b.1)?);
  let mut joined = Entries::default();
  for (name, entry) in held_a {
    let other = held_b.get(name);
    if matches!(name, Key::Object(..)) || (other.is_none() && b.0.is_none()) {
      continue;
    }
    let entry = Entry {
      value: other.map_or_else(|| entry.value.clone(), |other| entry.value.join(&other.value)),
      present: entry.present && other.is_some_and(|other| other.present),
    };
    joined.insert(name.clone(), entry);
  }
  if a.0.is_some() {
    for (name, entry) in held_b {
      if !matches!(name, Key::Object(..)) && !held_a.contains_key(name) {
        let entry = Entry {
          value: entry.value.clone(),
          present: false,
        };
        joined.insert(name.clone(), entry);
      }
    }
  }
  still_known(joined)
}

/// What a dict that may hold other keys too is known to hold, as [`Ty::Dict`] keeps it: nothing
/// where that is nothing, or more than is followed.
pub(crate) fn still_known(entries: Entries) -> Option<Shared<Entries>> {
  (!entries.is_empty() && entries.len() <= MAX_ENTRIES).then(|| Shared::new(entries))
}

/// The longest text both `a` and `b` start with.
fn common_start<'a>(a: &'a str, b: &str) -> &'a str {
  let length = a
    .char_indices()
    .zip(b.chars())
    .find(|((_, x), y)| x != y)
    .map_or(a.len().min(b.len()), |((at, _), _)| at);
  // On a character boundary of `a` (the shorter, where `b` runs out).
  let mut length = length.min(a.len());
  while !a.is_char_boundary(length) {
    length -= 1;
  }
  &a[..length]
}

/// The longest text both `a` and `b` end with.
fn common_end<'a>(a: &'a str, b: &str) -> &'a str {
  let mut length = 0;
  for (x, y) in a.chars().rev().zip(b.chars().rev()) {
    if x != y {
      break;
    }
    length += x.len_utf8();
  }
  &a[a.len() - length..]
}

/// Those of `members`, a value that is one of them, that going through gives items of, each read
/// by `load`. An empty collection gives nothing: a loop over it runs no pass (8.3). `None`
/// cannot be gone through, so the path where the value is `None` ends there.
pub fn holding_something<'a>(members: &'a [Ty], load: &dyn Fn(&Ty) -> Ty) -> Vec<&'a Ty> {
  members
    .iter()
    .filter(|member| **member != Ty::None && !load(member).holds_nothing())
    .collect()
}

/// What `members` of a union may be that the program's state is reached through, each once (see
/// [`Ty::reaches_state`]): those of a member that is one of several kinds taken on trust (what is
/// left of a collection's elements once some were taken out) among them.
fn reaching_among(members: Vec<Ty>) -> Vec<Ty> {
  let mut reaching: Vec<Ty> = Vec::new();
  let mut pending = members;
  pending.reverse();
  while let Some(member) = pending.pop() {
    match member {
      Ty::Declared(inner) => pending.push(*inner),
      Ty::Union(inner) => pending.extend(inner.into_iter().rev()),
      member if member.reaches_state() && !reaching.contains(&member) => reaching.push(member),
      _ => {}
    }
  }
  reaching
}
