//! An attribute a method sets on `self` that no object of the class has room for: the class and every
//! one it inherits from has a `__slots__`, so its objects have no `__dict__`, and none of them lists
//! the name. Setting it raises `AttributeError` (3.3.2.4).

use std::collections::HashSet;

use diagnostics::{Diagnostic, Rule};
use tycheck::{Analysis, Class};

use super::Findings;

pub(super) fn check(analysis: &Analysis<'_>, findings: &mut Findings) {
  for class in analysis.classes().filter(|class| class.slots().next().is_some()) {
    // An object of a class made from it may have a `__dict__`, or a slot of that name.
    let family: Vec<Class<'_>> = class.subclasses().flat_map(Class::mro).collect();
    if !family.iter().copied().all(Class::has_only_slots) || class.has_unknown_base() {
      continue;
    }
    let has: HashSet<String> = family
      .iter()
      .flat_map(|member| {
        let listed = member.slots().map(|slot| member.mangled(slot));
        // A property, or something else that takes the write.
        listed.chain(member.attributes().map(|(name, _)| name.to_string()))
      })
      .collect();
    for method in class.methods().filter(|method| method.takes_the_object()) {
      for (attr, range) in &method.on_self().assigned {
        if has.contains(&class.mangled(attr)) || (attr.starts_with("__") && attr.ends_with("__")) {
          continue;
        }
        let message = format!("`{}` has no attribute `{attr}`", class.name());
        findings.report(
          method.module(),
          Diagnostic::new(Rule::MissingAttribute, message, *range)
            .with_note("its `__slots__` does not list it, so setting it raises `AttributeError`"),
        );
      }
    }
  }
}
