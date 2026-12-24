//! The lint pass: checks that walk what inference found, once it is done.
//!
//! A lint sees the project through [`Analysis`], which can be read and not changed, so nothing
//! here can affect what is inferred or what any other check finds. What has to be decided while
//! the code is followed, because it depends on the path, is reported by inference itself.
//!
//! What is found here is likely, not proven, and is reported by a rule that is a lint; but for an
//! attribute read from `self` that nothing sets, which is an error unless the program gives a
//! reason to doubt it (see [`unset_attributes`]), and one set that `__slots__` leaves no room for
//! (see [`unlisted_slots`]) or that is a property without a setter (see [`refused_assignments`]).

mod refused_assignments;
mod unawaited_coroutines;
mod unlisted_slots;
mod unread_attributes;
mod unset_attributes;

use diagnostics::{Diagnostic, DiagnosticBundle, Rule, RuleKind};
use tycheck::Analysis;

/// Every lint of this pass, in the order they run.
const LINTS: &[fn(&Analysis<'_>, &mut Findings)] = &[
  unset_attributes::check,
  unlisted_slots::check,
  refused_assignments::check,
  unread_attributes::check,
  unawaited_coroutines::check,
];

/// What the lints report, for each module.
struct Findings(Vec<DiagnosticBundle>);

impl Findings {
  fn report(&mut self, module: usize, finding: Diagnostic) {
    debug_assert!(
      matches!(finding.rule.kind(), RuleKind::Lint(_)) || matches!(finding.rule, Rule::UnsetAttribute | Rule::MissingAttribute),
      "`{}` is not a lint",
      finding.rule
    );
    self.0[module].push(finding);
  }
}

/// Runs every lint: what they report, for each module.
pub(crate) fn run(analysis: &Analysis<'_>) -> Vec<DiagnosticBundle> {
  let mut findings = Findings(vec![DiagnosticBundle::default(); analysis.modules().len()]);
  for lint in LINTS {
    lint(analysis, &mut findings);
  }
  findings.0
}
