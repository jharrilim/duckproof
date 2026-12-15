//! What a project says of how it is checked: `[tool.duckproof]` in its `pyproject.toml`.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{fs, io};

use diagnostics::{Level, Levels, LineIndex, Rule, RuleKind, TextSize};
use serde::Deserialize;
use toml::Spanned;

#[derive(Debug, Default, PartialEq)]
pub struct Settings {
  pub levels: Levels,
}

#[derive(Deserialize)]
struct Pyproject {
  tool: Option<Tool>,
}

#[derive(Deserialize)]
struct Tool {
  duckproof: Option<Written>,
}

/// `[tool.duckproof]` as it is written. A name not known is an error: ignored, it would look
/// like it had been heard.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
  #[serde(default)]
  rules: BTreeMap<Spanned<String>, Spanned<String>>,
}

/// The settings for checking `paths` together: those of the nearest `pyproject.toml`, in the
/// directory all of them are in or one around it, that has any for duckproof. What is wrong with
/// them, ready to print, if they cannot be used.
pub fn for_paths(paths: &[PathBuf]) -> Result<Settings, String> {
  let Some(directory) = common_directory(paths) else {
    return Ok(Settings::default());
  };
  for directory in directory.ancestors() {
    let file = directory.join("pyproject.toml");
    let source = match fs::read_to_string(&file) {
      Ok(source) => source,
      Err(err) if matches!(err.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => continue,
      Err(err) => return Err(format!("error: {}: {err}", file.display())),
    };
    if let Some(settings) = parse(&file, &source)? {
      return Ok(settings);
    }
  }
  Ok(Settings::default())
}

/// The innermost directory every one of `paths` is in. A path that is not there is left to be
/// reported where it is read.
fn common_directory(paths: &[PathBuf]) -> Option<PathBuf> {
  paths
    .iter()
    .filter_map(|path| {
      let path = fs::canonicalize(path).ok()?;
      match path.is_dir() {
        true => Some(path),
        false => path.parent().map(Path::to_path_buf),
      }
    })
    .reduce(|a, b| a.components().zip(b.components()).take_while(|(a, b)| a == b).map(|(a, _)| a).collect())
}

/// The settings in `source`, the text of `file`; `None` if it has none for duckproof.
fn parse(file: &Path, source: &str) -> Result<Option<Settings>, String> {
  let written: Pyproject =
    toml::from_str(source).map_err(|err| format!("error: {}: {}", file.display(), err.to_string().trim_end()))?;
  let Some(written) = written.tool.and_then(|tool| tool.duckproof) else {
    return Ok(None);
  };

  let mut settings = Settings::default();
  let mut problems = Vec::new();
  for (code, level) in written.rules {
    if let Err((at, problem)) = set_level(&mut settings.levels, &code, &level) {
      problems.push((at, problem));
    }
  }
  if problems.is_empty() {
    return Ok(Some(settings));
  }
  problems.sort();
  let index = LineIndex::new(source);
  let mut out = String::new();
  for (at, problem) in problems {
    let (line, column) = index.line_column(TextSize::new(u32::try_from(at).unwrap_or(0)));
    let _ = writeln!(out, "error: {}:{line}:{column}: {problem}", file.display());
  }
  Err(out.trim_end().to_string())
}

/// Gives the rule written as `code` the level written as `level`; or where what is wrong with
/// them is, and what.
fn set_level(levels: &mut Levels, code: &Spanned<String>, level: &Spanned<String>) -> Result<(), (usize, String)> {
  let at_code = code.span().start;
  let Some(rule) = Rule::from_code(code.get_ref()) else {
    // Written without its area, perhaps.
    let meant = Rule::ALL
      .iter()
      .find(|rule| rule.code().split("::").nth(1) == Some(code.get_ref()))
      .map(|rule| format!(": did you mean `{rule}`?"))
      .unwrap_or_default();
    return Err((at_code, format!("there is no rule `{}`{meant}", code.get_ref())));
  };
  let Some(parsed) = Level::from_name(level.get_ref()) else {
    let names: Vec<String> = Level::ALL.iter().map(|level| format!("\"{}\"", level.name())).collect();
    return Err((
      level.span().start,
      format!("`{}` is not a level: use {}", level.get_ref(), names.join(", ")),
    ));
  };
  levels.set(rule, parsed).map_err(|_| {
    let why = match rule.kind() {
      RuleKind::Error if rule.unproven() != rule => format!(
        "`{rule}` is an error, which is proven and has no level; where it is only likely it is `{}`, which has one",
        rule.unproven()
      ),
      RuleKind::Error => format!("`{rule}` is an error, which is proven and has no level"),
      _ => format!("`{rule}` answers what the code asks, and has no level"),
    };
    (at_code, why)
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  fn parsed(source: &str) -> Result<Option<Settings>, String> {
    parse(Path::new("pyproject.toml"), source)
  }

  #[test]
  fn a_file_without_settings_for_duckproof_has_none() {
    assert_eq!(parsed(""), Ok(None));
    assert_eq!(parsed("[project]\nname = \"x\"\n[tool.ruff]\nline-length = 100\n"), Ok(None));
    assert_eq!(parsed("[tool.duckproof]\n"), Ok(Some(Settings::default())));
  }

  #[test]
  fn levels_are_read() {
    let settings = parsed("[tool.duckproof.rules]\n\"type::may-fail\" = \"off\"\n").unwrap().unwrap();
    let mut levels = Levels::default();
    levels.set(Rule::MayFail, Level::Off).unwrap();
    assert_eq!(settings.levels, levels);
  }

  #[test]
  fn every_problem_is_said_where_it_is() {
    let problems = parsed(
      "[tool.duckproof.rules]\n\
       \"type::arity\" = \"off\"\n\
       may-fail = \"off\"\n\
       \"type::may-fail\" = \"warning\"\n\
       \"reveal::type\" = \"off\"\n\
       \"syntax::error\" = \"off\"\n\
       \"type::nothing\" = \"off\"\n",
    )
    .unwrap_err();
    assert_eq!(
      problems,
      "error: pyproject.toml:2:1: `type::arity` is an error, which is proven and has no level; where it is \
       only likely it is `type::maybe-arity`, which has one\n\
       error: pyproject.toml:3:1: there is no rule `may-fail`: did you mean `type::may-fail`?\n\
       error: pyproject.toml:4:20: `warning` is not a level: use \"error\", \"warn\", \"off\"\n\
       error: pyproject.toml:5:1: `reveal::type` answers what the code asks, and has no level\n\
       error: pyproject.toml:6:1: `syntax::error` is an error, which is proven and has no level\n\
       error: pyproject.toml:7:1: there is no rule `type::nothing`"
    );
  }

  #[test]
  fn a_name_not_known_is_a_problem() {
    let problem = parsed("[tool.duckproof]\nrule = {}\n").unwrap_err();
    assert!(problem.contains("unknown field `rule`"), "{problem}");
  }
}
