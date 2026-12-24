//! An attribute a method sets on `self` that is a property without a setter, for every object the method
//! may be called on: a data descriptor takes the assignment, and that one raises `AttributeError`
//! (3.3.2.2).

use diagnostics::{Diagnostic, Rule};
use tycheck::{Analysis, Class};

use super::Findings;

pub(super) fn check(analysis: &Analysis<'_>, findings: &mut Findings) {
  for class in analysis
    .classes()
    .filter(|class| class.methods().next().is_some())
  {
    for method in class.methods().filter(|method| method.takes_the_object()) {
      for (attr, range) in &method.on_self().assigned {
        // Under a test of the property, what it gives says whether the assignment is ever come to.
        if method.on_self().tested.contains(attr) {
          continue;
        }
        let name = class.mangled(attr);
        // A class that inherits the method may have something else there, and be the one it is called on.
        let refused = class
          .subclasses()
          .all(|class: Class<'_>| class.refuses_assignment(&name));
        // Set on something that is not `self`, it may be the class that is given another.
        if !refused || analysis.sets_on_others(&name) {
          continue;
        }
        let message = format!("property `{attr}` of `{}` has no setter", class.name());
        findings.report(
          method.module(),
          Diagnostic::new(Rule::MissingAttribute, message, *range)
            .with_note("setting it raises `AttributeError`"),
        );
      }
    }
  }
}
