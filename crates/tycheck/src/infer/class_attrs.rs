//! A class's attributes as the checker keeps them ([`Attrs`]), and which functions the classes'
//! attributes hold, kept up to date as they change ([`HeldByClasses`]).

use std::sync::atomic::{AtomicU64, Ordering};

use crate::hash::{HashMap, IndexMap};
use crate::ty::{FuncId, Ty};

/// Numbers each version of an [`Attrs`]: a new one, a copy, or one that may have been changed
/// since, each takes the next.
static NEXT_STAMP: AtomicU64 = AtomicU64::new(1);

fn next_stamp() -> u64 {
  NEXT_STAMP.fetch_add(1, Ordering::Relaxed)
}

/// The attributes of a class, by name. Read as the map they are; each time they may be
/// changed (any `&mut` to the map), they take a new stamp, so that what was worked out from
/// them under the stamp they had is known to be out of date. No two versions share a stamp:
/// what was worked out under one is what the attributes hold while they keep it.
#[derive(Debug, Default)]
pub(crate) struct Attrs {
  map: IndexMap<String, Ty>,
  stamp: u64,
}

impl Attrs {
  /// The stamp of this version of the attributes.
  pub(crate) fn stamp(&self) -> u64 {
    self.stamp
  }
}

impl From<IndexMap<String, Ty>> for Attrs {
  fn from(map: IndexMap<String, Ty>) -> Attrs {
    Attrs {
      map,
      stamp: next_stamp(),
    }
  }
}

impl FromIterator<(String, Ty)> for Attrs {
  fn from_iter<I: IntoIterator<Item = (String, Ty)>>(items: I) -> Attrs {
    Attrs::from(items.into_iter().collect::<IndexMap<String, Ty>>())
  }
}

impl Clone for Attrs {
  /// A copy is a version of its own, which may change apart from this one.
  fn clone(&self) -> Attrs {
    Attrs::from(self.map.clone())
  }
}

impl PartialEq for Attrs {
  fn eq(&self, other: &Attrs) -> bool {
    self.map == other.map
  }
}

impl std::ops::Deref for Attrs {
  type Target = IndexMap<String, Ty>;
  fn deref(&self) -> &IndexMap<String, Ty> {
    &self.map
  }
}

impl std::ops::DerefMut for Attrs {
  fn deref_mut(&mut self) -> &mut IndexMap<String, Ty> {
    self.stamp = next_stamp();
    &mut self.map
  }
}

impl<'a> IntoIterator for &'a Attrs {
  type Item = (&'a String, &'a Ty);
  type IntoIter = indexmap::map::Iter<'a, String, Ty>;
  fn into_iter(self) -> Self::IntoIter {
    self.map.iter()
  }
}

/// Which functions the attributes of the classes hold (see [`Ty::functions`]), for asking
/// whether any class holds one of a few: each class's are worked out again only once its
/// attributes have changed.
#[derive(Debug, Default)]
pub(crate) struct HeldByClasses {
  /// For each class, by number, the stamp of the attributes its functions were worked out
  /// from, and those functions, each once.
  classes: Vec<(u64, Vec<FuncId>)>,
  /// How many classes hold each function.
  holders: HashMap<FuncId, u32>,
  /// The stamp that was next when they were last brought up to date: if it still is, no
  /// attributes have changed since.
  checked_at: u64,
}

impl HeldByClasses {
  /// Brings what is known up to date with `attrs`, the attributes of each class, by number.
  pub(crate) fn update<'a>(&mut self, attrs: impl ExactSizeIterator<Item = &'a Attrs>) {
    let now = NEXT_STAMP.load(Ordering::Relaxed);
    if now == self.checked_at && attrs.len() == self.classes.len() {
      return;
    }
    let count = attrs.len();
    for (class, attrs) in attrs.enumerate() {
      if self.classes.get(class).is_some_and(|(stamp, _)| *stamp == attrs.stamp()) {
        continue;
      }
      let mut held = Vec::new();
      attrs.values().for_each(|ty| ty.functions(&mut held));
      held.sort_unstable();
      held.dedup();
      for id in &held {
        *self.holders.entry(*id).or_default() += 1;
      }
      let entry = (attrs.stamp(), held);
      match self.classes.get_mut(class) {
        Some(old) => {
          let (_, old) = std::mem::replace(old, entry);
          self.forget(&old);
        }
        None => self.classes.push(entry),
      }
    }
    // Classes that are no longer there.
    for (_, old) in self.classes.split_off(count.min(self.classes.len())) {
      self.forget(&old);
    }
    self.checked_at = now;
  }

  fn forget(&mut self, held: &[FuncId]) {
    for id in held {
      if let Some(count) = self.holders.get_mut(id) {
        *count -= 1;
        if *count == 0 {
          self.holders.remove(id);
        }
      }
    }
  }

  /// Whether some class holds function `id`, as of the last [`HeldByClasses::update`].
  pub(crate) fn holds(&self, id: FuncId) -> bool {
    self.holders.contains_key(&id)
  }
}
