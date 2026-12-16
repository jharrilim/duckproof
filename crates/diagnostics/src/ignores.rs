//! Comments that ask for what is found on their line not to be reported:
//!
//! ```python
//! shell = get_ipython()  # duckproof: ignore[name::undefined] IPython provides it
//! ```
//!
//! This is the one way not to hear of an error, which is for where the checker is wrong, or the
//! code fails on purpose. So each names the rules it is about and says why, is for its own line
//! alone, and is reported once there is nothing for it to ignore.

use crate::{Diagnostic, DiagnosticBundle, LineIndex, Rule, RuleKind, TextRange, TextSize};

/// A comment of a file that is written as an ignore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ignore {
  /// From its `#` to the end of the line.
  pub range: TextRange,
  /// The rules it names, with where; or why it cannot be used.
  pub rules: Result<Vec<(Rule, TextRange)>, String>,
}

impl Ignore {
  /// The ignore in `comment`, the text of a comment that starts at `start`, after whatever else
  /// it says (`# type: ignore  # duckproof: ignore[...] ...`). `None` if there is none.
  pub fn parse(comment: &str, start: TextSize) -> Option<Ignore> {
    let (at, after) = comment.match_indices('#').find_map(|(at, _)| {
      let rest = comment[at + 1..].trim_start().strip_prefix("duckproof")?;
      let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix("ignore")?;
      let more = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
      (!rest.starts_with(more)).then_some((at, rest))
    })?;
    // Where `part`, a piece of the comment, is in the file.
    let range_of = |part: &str| {
      let before = part.as_ptr() as usize - comment.as_ptr() as usize;
      TextRange::at(start + TextSize::of(&comment[..before]), TextSize::of(part))
    };
    Some(Ignore {
      range: range_of(comment[at..].trim_end()),
      rules: rules(after, range_of),
    })
  }
}

/// Where a file has `# type: ignore` comments (PEP 484), which are written for type checkers that
/// read annotations: each answers whatever one says of its line. So here they are about what rests
/// on the same type information ([`Diagnostic::on_types`]), and never an error, which is proven
/// whatever is declared. The codes one may name (`ignore[arg-type]`) are another checker's, and not
/// read. One that nothing needs is not reported: it may be there for the other checker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeIgnores {
  /// Where each one starts.
  pub at: Vec<TextSize>,
  /// One stands alone before any code, naming nothing: it is for the whole file.
  pub whole_file: bool,
}

impl TypeIgnores {
  /// Adds the one in `comment`, the text of a comment that starts at `start`, if there is one,
  /// after whatever else it says (`# noqa  # type: ignore`). `before_code`, if nothing but
  /// comments comes before it.
  pub fn add(&mut self, comment: &str, start: TextSize, before_code: bool) {
    let found = comment.match_indices('#').find_map(|(at, _)| {
      let rest = comment[at + 1..].trim_start().strip_prefix("type:")?;
      let rest = rest.trim_start().strip_prefix("ignore")?;
      let ends = rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == '[' || c == '#');
      ends.then_some((at, rest))
    });
    if let Some((at, rest)) = found {
      self.at.push(start);
      self.whole_file |= before_code && at == 0 && !rest.trim_start().starts_with('[');
    }
  }
}

/// Reads `[rule, rule] reason`.
fn rules(text: &str, range_of: impl Fn(&str) -> TextRange) -> Result<Vec<(Rule, TextRange)>, String> {
  const FORM: &str = "write `# duckproof: ignore[rule] reason`";
  let Some((list, reason)) = text
    .trim_start()
    .strip_prefix('[')
    .and_then(|rest| rest.split_once(']'))
  else {
    return Err(format!("it names no rule: {FORM}"));
  };
  let mut found = Vec::new();
  for part in list.split(',') {
    let code = part.trim();
    if code.is_empty() {
      return Err(format!("it names no rule: {FORM}"));
    }
    let rule = Rule::from_code(code).ok_or_else(|| Rule::unknown(code))?;
    if !rule.can_be_ignored() {
      return Err(format!("`{rule}` cannot be ignored"));
    }
    found.push((rule, range_of(code)));
  }
  let reason = reason.trim();
  // Another comment after it is not why.
  if reason.is_empty() || reason.starts_with('#') {
    return Err(format!("it does not say why: {FORM}"));
  }
  Ok(found)
}

impl Rule {
  /// Not what is said of the ignores themselves, nor what the code asks for.
  fn can_be_ignored(self) -> bool {
    !matches!(self, Rule::UnusedIgnore | Rule::InvalidIgnore) && self.kind() != RuleKind::Information
  }
}

impl DiagnosticBundle {
  /// Drops what the `# type: ignore` comments of the file `source` are about. How many findings
  /// were dropped.
  pub fn ignore_types(&mut self, ignores: &TypeIgnores, source: &str) -> usize {
    if ignores.at.is_empty() {
      return 0;
    }
    let index = LineIndex::new(source);
    let line = |offset| index.line_column(offset).0;
    let ignored: Vec<_> = ignores.at.iter().map(|at| line(*at)).collect();
    let before = self.items.len();
    self.items.retain(|found| {
      // On its first line or its last, as for `# duckproof: ignore`.
      let on_ignored = || [found.span.start(), found.span.end()].into_iter().any(|at| ignored.contains(&line(at)));
      !found.on_types || found.rule.is_error() || !(ignores.whole_file || on_ignored())
    });
    before - self.items.len()
  }

  /// Drops what `ignores`, the ignores of the file `source`, ask not to be reported, and reports
  /// those that cannot be used. One that names a rule for nothing is reported too, where the
  /// file was `checked` (one that does not parse is not). How many findings were dropped.
  pub fn ignore(&mut self, ignores: &[Ignore], source: &str, checked: bool) -> usize {
    if ignores.is_empty() {
      return 0;
    }
    let index = LineIndex::new(source);
    let line = |offset| index.line_column(offset).0;
    let mut used: Vec<(usize, Rule)> = Vec::new();
    let before = self.items.len();
    self.items.retain(|found| {
      // Where it is reported, or where the code it is about ends: a comment cannot be written
      // in the middle of a string, or of a line that goes on after a backslash.
      let lines = [line(found.span.start()), line(found.span.end())];
      let mut ignored = false;
      for (id, ignore) in ignores.iter().enumerate() {
        if let Ok(rules) = &ignore.rules
          && rules.iter().any(|(rule, _)| *rule == found.rule)
          && lines.contains(&line(ignore.range.start()))
        {
          used.push((id, found.rule));
          ignored = true;
        }
      }
      !ignored
    });
    let dropped = before - self.items.len();
    for (id, ignore) in ignores.iter().enumerate() {
      match &ignore.rules {
        Err(why) => self.push(
          Diagnostic::new(Rule::InvalidIgnore, format!("this ignores nothing: {why}"), ignore.range),
        ),
        Ok(rules) if checked => {
          for (rule, range) in rules.iter().filter(|(rule, _)| !used.contains(&(id, *rule))) {
            self.push(Diagnostic::new(
              Rule::UnusedIgnore,
              format!("nothing on this line is reported by `{rule}`"),
              *range,
            ));
          }
        }
        Ok(_) => {}
      }
    }
    dropped
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn parsed(comment: &str) -> Option<Result<Vec<&'static str>, String>> {
    Ignore::parse(comment, TextSize::new(10)).map(|ignore| {
      let rules = ignore.rules?;
      for (rule, range) in &rules {
        let at = usize::from(range.start()) - 10;
        assert_eq!(&comment[at..at + usize::from(range.len())], rule.code());
      }
      Ok(rules.into_iter().map(|(rule, _)| rule.code()).collect())
    })
  }

  #[test]
  fn an_ignore_names_rules_and_says_why() {
    for comment in [
      "# duckproof: ignore[type::arity] called by name elsewhere",
      "#duckproof:ignore[type::arity] see #12",
      "# type: ignore  # duckproof: ignore[ type::arity ]: on purpose, é [sic]",
    ] {
      assert_eq!(parsed(comment), Some(Ok(vec!["type::arity"])), "{comment}");
    }
    assert_eq!(
      parsed("# é duckproof  # duckproof: ignore[type::arity,  name::undefined] both"),
      Some(Ok(vec!["type::arity", "name::undefined"]))
    );
  }

  #[test]
  fn type_ignores_are_found_as_type_checkers_do() {
    let found = |comment: &str, before_code| {
      let mut ignores = TypeIgnores::default();
      ignores.add(comment, TextSize::new(0), before_code);
      (!ignores.at.is_empty(), ignores.whole_file)
    };
    for comment in [
      "# type: ignore",
      "#type:ignore",
      "# type: ignore # why",
      "# type: ignore because",
      "# é  # noqa: F401  # type: ignore",
    ] {
      assert_eq!(found(comment, false), (true, false), "{comment}");
    }
    assert_eq!(found("# type: ignore", true), (true, true));
    // Only one that names nothing, and is all there is, is for the whole file.
    assert_eq!(found("# type: ignore[arg-type]", true), (true, false));
    assert_eq!(found("# type: ignore [misc]", true), (true, false));
    for comment in ["# type: ignored", "# type: int", "# types: ignore", "# ignore", "# pyright: ignore"] {
      assert_eq!(found(comment, true), (false, false), "{comment}");
    }
  }

  #[test]
  fn other_comments_are_not_ignores() {
    for comment in [
      "# duckproof: Literal[1]",
      "# duckproof: ignores nothing",
      "# duckproof is told to ignore[type::arity] this",
      "# type: ignore[type::arity]",
    ] {
      assert_eq!(parsed(comment), None, "{comment}");
    }
  }

  #[test]
  fn one_that_is_not_complete_cannot_be_used() {
    for (comment, why) in [
      ("# duckproof: ignore", "names no rule"),
      ("# duckproof: ignore because", "names no rule"),
      ("# duckproof: ignore[] because", "names no rule"),
      ("# duckproof: ignore[type::arity, ] because", "names no rule"),
      ("# duckproof: ignore[type::arity because", "names no rule"),
      ("# duckproof: ignore[arity] because", "did you mean `type::arity`?"),
      ("# duckproof: ignore[reveal::type] because", "`reveal::type` cannot be ignored"),
      ("# duckproof: ignore[ignore::unused] because", "`ignore::unused` cannot be ignored"),
      ("# duckproof: ignore[type::arity]", "does not say why"),
      ("# duckproof: ignore[type::arity]  # noqa", "does not say why"),
    ] {
      let problem = parsed(comment).unwrap().unwrap_err();
      assert!(problem.contains(why), "{comment}: {problem}");
    }
  }
}
