//! The documented list of rules is the list the checker reports by
//! (`crates/diagnostics/src/rules.rs`).

use diagnostics::{Rule, RuleKind};

const REFERENCE: &str = include_str!("../site/src/content/docs/docs/reference/diagnostics.md");

/// The section a rule is described in: its own, or that of the error it stands for.
fn section(rule: Rule) -> &'static str {
  rule.problem().code()
}

fn row(rule: Rule) -> String {
  let kind = match rule.kind() {
    RuleKind::Error => "error",
    RuleKind::Lint(_) => "lint",
    RuleKind::Information => "info",
  };
  let anchor = section(rule).replace("::", "");
  format!("| [`{rule}`](#{anchor}) | {kind} | {} |", rule.summary())
}

#[test]
fn the_reference_lists_every_rule() {
  let expected: Vec<String> = Rule::ALL.iter().map(|rule| row(*rule)).collect();
  let listed: Vec<&str> = REFERENCE
    .lines()
    .filter(|line| line.starts_with("| [`"))
    .collect();
  assert!(
    listed == expected,
    "the table under \"All codes\" in reference/diagnostics.md should be:\n\n{}\n",
    expected.join("\n")
  );
}

#[test]
fn the_reference_describes_every_rule() {
  for rule in Rule::ALL {
    let heading = format!("\n### {}\n", section(*rule));
    let (_, rest) = REFERENCE
      .split_once(&heading)
      .unwrap_or_else(|| panic!("reference/diagnostics.md has no section `### {}`", section(*rule)));
    let text = rest.split("\n### ").next().unwrap_or(rest);
    // One that stands for an error is named there, with when it is given instead.
    if *rule != rule.problem() {
      assert!(
        text.contains(&format!("`{rule}`")),
        "`### {}` in reference/diagnostics.md does not say when it is `{rule}`",
        section(*rule)
      );
    }
  }
}
