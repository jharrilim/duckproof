//! What the user wants of each lint: reported as an error, as a warning, or not at all.
//!
//! This is applied once to what was found, after checking. What a lint is about may also decide
//! what is inferred (a failure a handler catches, say), and that does not depend on whether
//! anyone wants to hear of it.

use std::collections::HashMap;

use crate::{DiagnosticBundle, Rule, RuleKind, Severity};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
  Error,
  Warn,
  Off,
}

impl Level {
  pub const ALL: &'static [Level] = &[Level::Error, Level::Warn, Level::Off];

  /// As it is written in settings.
  pub const fn name(self) -> &'static str {
    match self {
      Level::Error => "error",
      Level::Warn => "warn",
      Level::Off => "off",
    }
  }

  pub fn from_name(name: &str) -> Option<Level> {
    Level::ALL.iter().copied().find(|level| level.name() == name)
  }
}

/// The level of each lint that was given one. Any other is a warning.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Levels {
  given: HashMap<Rule, Level>,
}

/// A rule that has no level to set: an error is proven, and `reveal_type` answers what the code
/// asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotALint;

impl Levels {
  pub fn set(&mut self, rule: Rule, level: Level) -> Result<(), NotALint> {
    match rule.kind() {
      RuleKind::Lint(_) => {
        self.given.insert(rule, level);
        Ok(())
      }
      RuleKind::Error | RuleKind::Information => Err(NotALint),
    }
  }

  /// Gives what each lint found the severity of its level, and drops what is off.
  pub fn apply(&self, bundle: &mut DiagnosticBundle) {
    bundle.items.retain_mut(|diagnostic| match self.given.get(&diagnostic.rule) {
      Some(Level::Error) => {
        diagnostic.severity = Severity::Error;
        true
      }
      Some(Level::Warn) | None => true,
      Some(Level::Off) => false,
    });
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::{Diagnostic, TextRange};

  fn found(rules: &[Rule]) -> DiagnosticBundle {
    let range = TextRange::default();
    DiagnosticBundle {
      items: rules.iter().map(|rule| Diagnostic::new(*rule, "", range)).collect(),
    }
  }

  #[test]
  fn each_lint_has_its_own_level() {
    let mut levels = Levels::default();
    levels.set(Rule::MayFail, Level::Off).unwrap();
    levels.set(Rule::MaybeUnbound, Level::Error).unwrap();
    levels.set(Rule::Annotation, Level::Warn).unwrap();
    let mut bundle = found(&[Rule::MayFail, Rule::MaybeUnbound, Rule::Annotation, Rule::UnreadAttribute, Rule::Arity]);
    levels.apply(&mut bundle);
    let left: Vec<_> = bundle.items.iter().map(|d| (d.rule, d.severity())).collect();
    assert_eq!(
      left,
      [
        (Rule::MaybeUnbound, Severity::Error),
        (Rule::Annotation, Severity::Warning),
        (Rule::UnreadAttribute, Severity::Warning),
        (Rule::Arity, Severity::Error),
      ]
    );
  }

  #[test]
  fn only_a_lint_has_a_level() {
    for rule in Rule::ALL {
      let set = Levels::default().set(*rule, Level::Off);
      assert_eq!(set.is_ok(), matches!(rule.kind(), RuleKind::Lint(_)), "{rule}");
    }
  }
}
