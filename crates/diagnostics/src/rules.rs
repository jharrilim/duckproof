//! Every rule duckproof reports by: its code, whether it is an error or a lint, and what it
//! says. This is the one list of them: a finding names its rule, and everything else about what
//! kind of finding it is comes from here. The documented list
//! (`site/src/content/docs/docs/reference/diagnostics.md`) is checked against it.
//!
//! - An **error** is proven: Python raises where the code runs that way.
//! - A **lint** is a likely mistake, which cannot be proven.
//!
//! An error found by way of something that is not proven (an annotation, a stub, a class other
//! code had hold of) is not an error: it is reported by the lint that stands for it, which is
//! what [`Rule::unproven`] gives. There is no way to report by an error's rule and call it
//! likely.

use crate::Severity;

/// What a rule's findings are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleKind {
  /// Proven.
  Error,
  /// Likely. One that stands for an error names it.
  Lint(Option<Rule>),
  /// Neither: an answer to something the code asks.
  Information,
}

macro_rules! rules {
  ($($rule:ident = $code:literal, $kind:expr, $summary:literal;)*) => {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Rule {
      $(#[doc = $summary] $rule,)*
    }

    impl Rule {
      /// Every rule, in the order they are documented.
      pub const ALL: &'static [Rule] = &[$(Rule::$rule,)*];

      /// What it is reported as: `area::name`.
      pub const fn code(self) -> &'static str {
        match self {
          $(Rule::$rule => $code,)*
        }
      }

      pub const fn kind(self) -> RuleKind {
        use RuleKind::{Error, Information, Lint};
        match self {
          $(Rule::$rule => $kind,)*
        }
      }

      /// When it is reported, in a sentence.
      pub const fn summary(self) -> &'static str {
        match self {
          $(Rule::$rule => $summary,)*
        }
      }
    }
  };
}

/// A lint that stands for `error` where that is not proven.
macro_rules! stands_for {
  ($error:ident) => {
    Lint(Some(Rule::$error))
  };
}

rules! {
  SyntaxError = "syntax::error", Error,
    "The file does not parse.";

  // Calls.
  Arity = "type::arity", Error,
    "A call passes too many positional arguments.";
  MaybeArity = "type::maybe-arity", stands_for!(Arity),
    "A call likely does not fit the number of arguments the function takes.";
  MissingArgument = "type::missing-argument", Error,
    "A required parameter gets no argument.";
  MaybeMissingArgument = "type::maybe-missing-argument", stands_for!(MissingArgument),
    "A required parameter likely gets no argument.";
  KeywordArgument = "type::keyword-argument", Error,
    "A keyword the function does not take, or two values for one parameter.";
  MaybeKeywordArgument = "type::maybe-keyword-argument", stands_for!(KeywordArgument),
    "A keyword the function likely does not take, or two values for one parameter.";
  DuckConstraint = "type::duck-constraint", Error,
    "An argument lacks what the function's body needs from it.";
  MaybeDuckConstraint = "type::maybe-duck-constraint", stands_for!(DuckConstraint),
    "An argument likely lacks what the function needs from it.";
  FailingCall = "type::failing-call", Error,
    "Following a call reaches a failure on every path.";
  MayFail = "type::may-fail", Lint(None),
    "Following a call reaches a failure on some paths, or one that is not proven.";
  NotCallable = "type::not-callable", Error,
    "A value that cannot be called is called.";
  MaybeNotCallable = "type::maybe-not-callable", stands_for!(NotCallable),
    "A value that likely cannot be called is called.";
  SwappedArguments = "type::swapped-arguments", Lint(None),
    "Two arguments look swapped.";
  ExhaustedIterator = "type::exhausted-iterator", Lint(None),
    "An iterator is given to a function that goes through it more than once: the second time, it gives nothing.";
  ChangedDuringIteration = "type::changed-during-iteration", Error,
    "A dict or set changes size while a loop goes through it: the loop's next step raises RuntimeError.";
  MaybeChangedDuringIteration = "type::maybe-changed-during-iteration", stands_for!(ChangedDuringIteration),
    "A dict or set may change size while a loop goes through it.";
  RemovedDuringIteration = "type::removed-during-iteration", Lint(None),
    "Items are taken out of a list while a loop goes through it: the loop skips the item after each.";
  IteratedTwice = "type::iterated-twice", Lint(None),
    "A parameter declared to take any iterable, an iterator included, is gone through more than once.";

  // Values and operators.
  NotAClass = "type::not-a-class", Error,
    "Something that is not a class is used where Python needs one.";
  MaybeNotAClass = "type::maybe-not-a-class", stands_for!(NotAClass),
    "Something that is likely not a class is used where Python needs one.";
  NotAnException = "type::not-an-exception", Error,
    "Something that is not an exception is raised, or named by an `except`.";
  MaybeNotAnException = "type::maybe-not-an-exception", stands_for!(NotAnException),
    "Something that is likely not an exception is raised, or named by an `except`.";
  NotIterable = "type::not-iterable", Error,
    "A value that cannot be iterated is looped over.";
  MaybeNotIterable = "type::maybe-not-iterable", stands_for!(NotIterable),
    "A value that likely cannot be iterated is looped over.";
  NotSized = "type::not-sized", Error,
    "`len()` is given a value that has no length.";
  MaybeNotSized = "type::maybe-not-sized", stands_for!(NotSized),
    "`len()` is given a value that likely has no length.";
  NotSubscriptable = "type::not-subscriptable", Error,
    "A value that cannot be indexed is indexed.";
  MaybeNotSubscriptable = "type::maybe-not-subscriptable", stands_for!(NotSubscriptable),
    "A value that likely cannot be indexed is indexed.";
  NotAwaitable = "type::not-awaitable", Error,
    "A value that cannot be awaited is awaited.";
  MaybeNotAwaitable = "type::maybe-not-awaitable", stands_for!(NotAwaitable),
    "A value that likely cannot be awaited is awaited.";
  UnawaitedCoroutine = "type::unawaited-coroutine", Lint(None),
    "A coroutine is made and dropped without being awaited, so its body never runs.";
  UnsupportedOperand = "type::unsupported-operand", Error,
    "An operator is used on values that do not support it.";
  MaybeUnsupportedOperand = "type::maybe-unsupported-operand", stands_for!(UnsupportedOperand),
    "An operator is used on values that likely do not support it.";
  BadValue = "type::bad-value", Error,
    "A value of the right type is one Python refuses there, with ValueError.";
  MaybeBadValue = "type::maybe-bad-value", stands_for!(BadValue),
    "A value of the right type is likely one Python refuses there, with ValueError.";
  DivisionByZero = "type::division-by-zero", Error,
    "A division by a value known to be zero.";
  MaybeDivisionByZero = "type::maybe-division-by-zero", stands_for!(DivisionByZero),
    "A division by a value that is likely zero.";
  IndexOutOfRange = "type::index-out-of-range", Error,
    "A known index past the end of a tuple, string or list.";
  MaybeIndexOutOfRange = "type::maybe-index-out-of-range", stands_for!(IndexOutOfRange),
    "An index likely past the end of a tuple, string or list.";
  MissingKey = "type::missing-key", Error,
    "A dict or set is asked for a key or member it certainly does not hold.";
  MaybeMissingKey = "type::maybe-missing-key", stands_for!(MissingKey),
    "A dict or set is asked for a key or member it likely does not hold.";
  BadFormat = "type::bad-format", Error,
    "Formatting a string raises: too few or too many values, or one of the wrong kind.";
  MaybeBadFormat = "type::maybe-bad-format", stands_for!(BadFormat),
    "Formatting a string likely raises.";

  // Attributes.
  MissingAttribute = "type::missing-attribute", Error,
    "An attribute is read that the object certainly lacks.";
  MaybeMissingAttribute = "type::maybe-missing-attribute", stands_for!(MissingAttribute),
    "An attribute is read that the object likely lacks.";
  UnsetAttribute = "type::unset-attribute", Error,
    "An attribute is read that no class of the object ever sets.";
  MaybeUnsetAttribute = "type::maybe-unset-attribute", stands_for!(UnsetAttribute),
    "An attribute is read that no class of the object sets, but some object may have it.";
  UnreadAttribute = "type::unread-attribute", Lint(None),
    "A private attribute is set but never read, beside one with a close name that is.";

  // Annotations.
  Annotation = "type::annotation", Lint(None),
    "A value certainly does not fit an annotation.";

  // Names.
  Undefined = "name::undefined", Error,
    "A name is read that nothing binds.";
  MaybeUndefined = "name::maybe-undefined", stands_for!(Undefined),
    "A name is read that likely nothing binds.";
  Unbound = "name::unbound", Error,
    "A local variable is read before anything assigns it.";
  MaybeUnbound = "name::maybe-unbound", Lint(None),
    "A local variable may be read before anything assigns it.";

  // Imports.
  MissingName = "import::missing-name", Error,
    "`from module import name`, where the module has no such name.";
  MaybeMissingName = "import::maybe-missing-name", stands_for!(MissingName),
    "`from module import name`, where the module likely has no such name.";
  MissingModule = "import::missing-module", Lint(None),
    "The standard library of the target Python has no such module.";
  Circular = "import::circular", Error,
    "Modules import each other and one reads a name the other has not bound yet.";
  MaybeCircular = "import::maybe-circular", stands_for!(Circular),
    "The same, where it fails only if one of them is imported first.";

  // Comments that ask for a finding not to be reported.
  InvalidIgnore = "ignore::invalid", Lint(None),
    "An ignore comment does not name a rule, or does not say why, and so ignores nothing.";
  UnusedIgnore = "ignore::unused", Lint(None),
    "An ignore comment names a rule that reports nothing on its line.";

  RevealType = "reveal::type", Information,
    "`reveal_type(...)` is called.";
}

impl Rule {
  pub fn from_code(code: &str) -> Option<Rule> {
    Rule::ALL.iter().copied().find(|rule| rule.code() == code)
  }

  /// What to say of `code`, which is no rule's.
  pub fn unknown(code: &str) -> String {
    // Written without its area, perhaps.
    let meant = Rule::ALL
      .iter()
      .find(|rule| rule.code().split("::").nth(1) == Some(code))
      .map(|rule| format!(": did you mean `{rule}`?"))
      .unwrap_or_default();
    format!("there is no rule `{code}`{meant}")
  }

  /// What its findings are reported as, unless the user says otherwise of a lint (see
  /// [`crate::Levels`]).
  pub const fn severity(self) -> Severity {
    match self.kind() {
      RuleKind::Error => Severity::Error,
      RuleKind::Lint(_) => Severity::Warning,
      RuleKind::Information => Severity::Information,
    }
  }

  pub const fn is_error(self) -> bool {
    matches!(self.kind(), RuleKind::Error)
  }

  /// The rule for the same problem where it is not proven: for an error, the lint that stands
  /// for it. Any other is that already.
  pub fn unproven(self) -> Rule {
    match self {
      // These two say more than that it is not proven, and cover that.
      Rule::FailingCall => Rule::MayFail,
      Rule::Unbound => Rule::MaybeUnbound,
      // What the parser says rests on nothing else.
      Rule::SyntaxError => self,
      _ if !self.is_error() => self,
      _ => Rule::ALL
        .iter()
        .copied()
        .find(|rule| rule.kind() == RuleKind::Lint(Some(self)))
        .expect("every other error has a lint that stands for it"),
    }
  }

  /// The problem it is about, whether proven or not: the error it stands for, or itself.
  pub const fn problem(self) -> Rule {
    match self.kind() {
      RuleKind::Lint(Some(error)) => error,
      _ => self,
    }
  }
}

impl std::fmt::Display for Rule {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(self.code())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn codes_are_not_shared() {
    let codes: std::collections::HashSet<&str> = Rule::ALL.iter().map(|rule| rule.code()).collect();
    assert_eq!(codes.len(), Rule::ALL.len());
  }

  #[test]
  fn every_error_but_the_parsers_has_a_lint_for_where_it_is_not_proven() {
    for rule in Rule::ALL.iter().filter(|rule| **rule != Rule::SyntaxError) {
      assert!(!rule.unproven().is_error(), "{rule}");
    }
  }

  #[test]
  fn a_lint_stands_for_an_error() {
    for rule in Rule::ALL {
      if let RuleKind::Lint(Some(error)) = rule.kind() {
        assert!(error.is_error(), "{rule}");
        assert_eq!(error.unproven(), *rule);
      }
    }
  }
}
