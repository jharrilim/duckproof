//! A map from numbers that copies of a state share the unchanged parts of: a copy costs nothing, a
//! write copies the way to one entry, and comparing two copies passes over what they still share.

use std::rc::Rc;

const BITS: u32 = 4;
const WIDTH: usize = 1 << BITS;

#[derive(Debug)]
enum Node<T> {
  Branch(Rc<[Option<Node<T>>; WIDTH]>),
  Leaves(Rc<[Option<T>; WIDTH]>),
}

impl<T> Clone for Node<T> {
  fn clone(&self) -> Self {
    match self {
      Node::Branch(children) => Node::Branch(children.clone()),
      Node::Leaves(entries) => Node::Leaves(entries.clone()),
    }
  }
}

impl<T> Node<T> {
  fn same(&self, other: &Node<T>) -> bool {
    match (self, other) {
      (Node::Branch(a), Node::Branch(b)) => Rc::ptr_eq(a, b),
      (Node::Leaves(a), Node::Leaves(b)) => Rc::ptr_eq(a, b),
      _ => false,
    }
  }

  fn child(&self, index: usize) -> Option<&Node<T>> {
    match self {
      Node::Branch(children) => children[index].as_ref(),
      Node::Leaves(_) => None,
    }
  }

  fn entry(&self, index: usize) -> Option<&T> {
    match self {
      Node::Leaves(entries) => entries[index].as_ref(),
      Node::Branch(_) => None,
    }
  }
}

/// See the [module](self). Its entries are gone through in the order of their numbers.
#[derive(Debug)]
pub struct SharedMap<T> {
  root: Option<Node<T>>,
  /// How many levels of branches are above the entries: enough for the highest number put in.
  height: u32,
}

impl<T> Clone for SharedMap<T> {
  fn clone(&self) -> Self {
    SharedMap {
      root: self.root.clone(),
      height: self.height,
    }
  }
}

impl<T> Default for SharedMap<T> {
  fn default() -> Self {
    SharedMap { root: None, height: 0 }
  }
}

fn index(key: u32, height: u32) -> usize {
  (key >> (BITS * height)) as usize & (WIDTH - 1)
}

impl<T> SharedMap<T> {
  fn covers(&self, key: u32) -> bool {
    key.checked_shr(BITS * (self.height + 1)).unwrap_or(0) == 0
  }

  pub fn get(&self, key: u32) -> Option<&T> {
    if !self.covers(key) {
      return None;
    }
    let mut node = self.root.as_ref()?;
    for height in (1..=self.height).rev() {
      node = node.child(index(key, height))?;
    }
    node.entry(index(key, 0))
  }

  pub fn contains_key(&self, key: u32) -> bool {
    self.get(key).is_some()
  }

  /// Whether the two are one map, never written since one was copied from the other. Not whether
  /// they are equal: that is `==`.
  pub fn same(&self, other: &SharedMap<T>) -> bool {
    match (&self.root, &other.root) {
      (Some(a), Some(b)) => self.height == other.height && a.same(b),
      (None, None) => true,
      _ => false,
    }
  }

  /// Every entry, by number.
  pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
    let mut left: Vec<(&Node<T>, u32)> = self.root.iter().map(|root| (root, 0)).collect();
    let mut entries: Option<(&[Option<T>; WIDTH], u32, usize)> = None;
    std::iter::from_fn(move || {
      loop {
        if let Some((leaves, base, at)) = &mut entries {
          while *at < WIDTH {
            *at += 1;
            if let Some(entry) = &leaves[*at - 1] {
              return Some((*base | (*at as u32 - 1), entry));
            }
          }
          entries = None;
        }
        match left.pop()? {
          (Node::Leaves(leaves), base) => entries = Some((leaves, base << BITS, 0)),
          (Node::Branch(children), base) => {
            let children = children.iter().enumerate().rev();
            left.extend(children.filter_map(|(at, child)| Some((child.as_ref()?, base << BITS | at as u32))));
          }
        }
      }
    })
  }

  pub fn values(&self) -> impl Iterator<Item = &T> {
    self.iter().map(|(_, entry)| entry)
  }

  /// The entries that may differ between the two, by number, each as it is in either: all but
  /// those in the parts the two share.
  pub fn differing<'a>(&'a self, other: &'a SharedMap<T>) -> Vec<(u32, Option<&'a T>, Option<&'a T>)> {
    let mut found = Vec::new();
    let height = self.height.max(other.height);
    differing(
      (self.root.as_ref(), self.height),
      (other.root.as_ref(), other.height),
      height,
      0,
      &mut found,
    );
    found
  }
}

/// [`SharedMap::differing`], of two parts, each with its height, under the number `base`. The part
/// of a lower map is where the first child of a higher one's is.
fn differing<'a, T>(
  a: (Option<&'a Node<T>>, u32),
  b: (Option<&'a Node<T>>, u32),
  height: u32,
  base: u32,
  found: &mut Vec<(u32, Option<&'a T>, Option<&'a T>)>,
) {
  match (a.0, b.0) {
    (None, None) => return,
    (Some(x), Some(y)) if a.1 == b.1 && x.same(y) => return,
    _ => {}
  }
  for at in 0..WIDTH {
    let number = base << BITS | at as u32;
    if height == 0 {
      let entry = |part: Option<&'a Node<T>>| part.and_then(|node| node.entry(at));
      let (x, y) = (entry(a.0), entry(b.0));
      if x.is_some() || y.is_some() {
        found.push((number, x, y));
      }
      continue;
    }
    let child = |(part, own): (Option<&'a Node<T>>, u32)| match own == height {
      true => (part.and_then(|node| node.child(at)), height - 1),
      false => (part.filter(|_| at == 0), own),
    };
    differing(child(a), child(b), height - 1, number, found);
  }
}

impl<T: Clone> SharedMap<T> {
  /// The entry, to be changed in this copy alone.
  pub fn get_mut(&mut self, key: u32) -> Option<&mut T> {
    // Nothing is copied for one that is not there.
    self.contains_key(key).then(|| self.slot(key).as_mut())?
  }

  pub fn insert(&mut self, key: u32, entry: T) {
    *self.slot(key) = Some(entry);
  }

  /// Where the entry is or would be, no part of the way there shared.
  fn slot(&mut self, key: u32) -> &mut Option<T> {
    while !self.covers(key) {
      if let Some(root) = self.root.take() {
        let mut children = [const { None }; WIDTH];
        children[0] = Some(root);
        self.root = Some(Node::Branch(Rc::new(children)));
      }
      self.height += 1;
    }
    let mut at = &mut self.root;
    for height in (0..=self.height).rev() {
      let node = at.get_or_insert_with(|| match height {
        0 => Node::Leaves(Rc::new([const { None }; WIDTH])),
        _ => Node::Branch(Rc::new([const { None }; WIDTH])),
      });
      match node {
        Node::Branch(children) => at = &mut Rc::make_mut(children)[index(key, height)],
        Node::Leaves(entries) => return &mut Rc::make_mut(entries)[index(key, 0)],
      }
    }
    unreachable!("the entries are below the last branch")
  }
}

impl<T: PartialEq> PartialEq for SharedMap<T> {
  fn eq(&self, other: &SharedMap<T>) -> bool {
    self.same(other) || self.differing(other).into_iter().all(|(_, a, b)| a == b)
  }
}

#[cfg(test)]
mod tests {
  use super::SharedMap;
  use std::collections::BTreeMap;

  /// Numbers spread over several heights, the same each run.
  fn numbers(seed: u32) -> impl Iterator<Item = u32> {
    let mut state = seed;
    std::iter::repeat_with(move || {
      state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
      let number = state >> 8;
      match number % 5 {
        0 => number % 16,
        1 => number % 300,
        2 => number % 5_000,
        3 => number % 1_000_000,
        _ => u32::MAX - number % 40,
      }
    })
  }

  #[test]
  fn holds_what_an_ordinary_map_does() {
    let (mut map, mut plain) = (SharedMap::default(), BTreeMap::new());
    for (value, key) in numbers(1).take(2_000).enumerate() {
      assert_eq!(map.get(key), plain.get(&key));
      map.insert(key, value);
      plain.insert(key, value);
      if let Some(entry) = map.get_mut(key / 2) {
        *entry += 1;
        *plain.get_mut(&(key / 2)).unwrap() += 1;
      }
    }
    assert!(map.iter().eq(plain.iter().map(|(key, value)| (*key, value))));
  }

  #[test]
  fn a_copy_differs_in_what_was_written_since() {
    for start in [0, 3, 200] {
      let mut before = SharedMap::default();
      numbers(7).take(start).for_each(|key| before.insert(key, 0));
      let mut after = before.clone();
      assert!(after.same(&before));
      let mut written = BTreeMap::new();
      for key in numbers(9).take(30) {
        after.insert(key, 1);
        written.insert(key, (before.get(key).copied(), Some(1)));
      }
      let mut found: BTreeMap<_, _> = after
        .differing(&before)
        .into_iter()
        .map(|(key, now, then)| (key, (then.copied(), now.copied())))
        .collect();
      found.retain(|_, (then, now)| then != now);
      assert_eq!(found, written);
      assert!(after != before && !after.same(&before));
      let back: Vec<_> = before.differing(&after).into_iter().map(|(key, a, b)| (key, b, a)).collect();
      assert_eq!(back, after.differing(&before));
    }
  }

  #[test]
  fn equal_however_it_was_filled() {
    let keys: Vec<u32> = numbers(3).take(100).collect();
    let (mut one, mut other) = (SharedMap::default(), SharedMap::default());
    keys.iter().for_each(|key| one.insert(*key, *key));
    keys.iter().rev().for_each(|key| other.insert(*key, *key));
    assert!(one == other && !one.same(&other));
    other.insert(keys[50], 1);
    assert!(one != other);
  }
}
