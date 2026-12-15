//! `type::unread-attribute`: a private attribute set through `self` that nothing in the project
//! reads, where one close to it is read: `self._coerce_x = False` beside reads of `self._coerce`.
//! Likely a misspelling, which Python does not notice: the assignment makes a new attribute, and
//! what reads the intended one sees an older value or none. Not proven: it may be kept only to
//! hold a reference, or read by code outside the project.

use std::collections::HashSet;

use diagnostics::{Diagnostic, Rule};
use tycheck::Analysis;

use super::Findings;

pub(super) fn check(analysis: &Analysis<'_>, findings: &mut Findings) {
  let modules = analysis.modules();
  let reads: HashSet<&str> = modules
    .iter()
    .flat_map(|module| module.names.private_reads.iter().map(String::as_str))
    .collect();
  // In each file, the unread names set in methods of classes whose readers are all known
  // to the project, and those set in any other.
  let mut unread: Vec<HashSet<&str>> = vec![HashSet::new(); modules.len()];
  let mut unsure: Vec<HashSet<&str>> = vec![HashSet::new(); modules.len()];
  for function in analysis.functions() {
    let mut stores = function
      .on_self()
      .stores
      .iter()
      .map(String::as_str)
      .filter(|attr| hir::is_private(attr) && !reads.contains(attr))
      .peekable();
    if stores.peek().is_none() {
      continue;
    }
    let known = function
      .class()
      .is_some_and(|class| !class.may_be_read_unseen());
    let names = if known { &mut unread } else { &mut unsure };
    names[function.module()].extend(stores);
  }
  for (id, module) in modules.iter().enumerate() {
    for (attr, range) in &module.names.private_self_stores {
      let attr = attr.as_str();
      if !unread[id].contains(attr) || unsure[id].contains(attr) {
        continue;
      }
      let Some(close) = closest(attr, &reads) else {
        continue;
      };
      let message = format!("nothing in the project reads `{attr}`, but `{close}` is read");
      findings.report(
        id,
        Diagnostic::new(Rule::UnreadAttribute, message, *range).with_note(
          "likely a misspelling: what reads the other does not see this value, unless code outside the project reads this one",
        ),
      );
    }
  }
}

/// The private name in `names` closest to `attr`, if one is within two edits of it, at most
/// two characters longer or shorter, and not too short to say much (`_z` is near any `_xyz`).
fn closest<'a>(attr: &str, names: &HashSet<&'a str>) -> Option<&'a str> {
  names
    .iter()
    .filter(|name| hir::is_private(name) && name.len() >= 4 && name.len().abs_diff(attr.len()) <= 2)
    .filter_map(|name| {
      let distance = edit_distance(attr, name);
      (distance <= 2).then_some((distance, *name))
    })
    .min()
    .map(|(_, name)| name)
}

/// How many characters must be inserted, deleted or replaced to turn `a` into `b`.
fn edit_distance(a: &str, b: &str) -> usize {
  let b: Vec<char> = b.chars().collect();
  let mut previous: Vec<usize> = (0..=b.len()).collect();
  for (i, x) in a.chars().enumerate() {
    let mut current = vec![i + 1];
    for (j, y) in b.iter().enumerate() {
      let replace = previous[j] + usize::from(x != *y);
      current.push(replace.min(previous[j + 1] + 1).min(current[j] + 1));
    }
    previous = current;
  }
  previous[b.len()]
}
