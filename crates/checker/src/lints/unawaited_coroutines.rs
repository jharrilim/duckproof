//! `type::unawaited-coroutine`: a statement that only calls a coroutine function. Calling it makes
//! a coroutine, which runs none of the body (8.9.1); nothing keeps this one, so nothing can await
//! it, and the body never runs. Python raises nothing: it warns when the coroutine is destroyed
//! ("coroutine 'save' was never awaited"), so this is a lint.

use diagnostics::{Diagnostic, Rule};
use tycheck::Analysis;

use super::Findings;

pub(super) fn check(analysis: &Analysis<'_>, findings: &mut Findings) {
  for (module, range, name) in analysis.dropped_coroutines() {
    let message = format!("the coroutine `{name}` makes is never awaited, so its body never runs");
    findings.report(
      module,
      Diagnostic::new(Rule::UnawaitedCoroutine, message, range)
        .with_note("write `await` before the call, or hand the coroutine to what is to run it"),
    );
  }
}
