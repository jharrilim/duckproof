//! `[tool.duckproof]` in `pyproject.toml`, by running the command as a user would.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// One lint (`name::maybe-unbound`) and nothing else.
const LIKELY: &str = "def pick(kind):\n    if kind:\n        found = 1\n    return found\n";
/// The same, and one error (`type::arity`).
const LIKELY_AND_PROVEN: &str =
  "def pick(kind):\n    if kind:\n        found = 1\n    return found\n\n\npick(1, 2)\n";

/// A new directory for one test, holding `files`.
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
  let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("settings").join(name);
  if root.exists() {
    std::fs::remove_dir_all(&root).unwrap();
  }
  for (path, text) in files {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
  }
  root
}

fn run(directory: &Path, args: &[&str]) -> (i32, String, String) {
  let Output { status, stdout, stderr } = Command::new(env!("CARGO_BIN_EXE_duckproof"))
    .args(args)
    .current_dir(directory)
    .output()
    .unwrap();
  (
    status.code().unwrap(),
    String::from_utf8(stdout).unwrap(),
    String::from_utf8(stderr).unwrap(),
  )
}

fn rules(lines: &str) -> String {
  format!("[tool.duckproof.rules]\n{lines}\n")
}

#[test]
fn a_lint_is_a_warning_unless_it_is_given_a_level() {
  for (name, settings, code, reported) in [
    ("default", String::new(), 0, Some("warning[name::maybe-unbound]")),
    ("warn", rules("\"name::maybe-unbound\" = \"warn\""), 0, Some("warning[name::maybe-unbound]")),
    ("error", rules("\"name::maybe-unbound\" = \"error\""), 1, Some("error[name::maybe-unbound]")),
    ("off", rules("\"name::maybe-unbound\" = \"off\""), 0, None),
  ] {
    let root = project(name, &[("pyproject.toml", &settings), ("app.py", LIKELY)]);
    let (status, out, err) = run(&root, &["check", "."]);
    assert_eq!(status, code, "{name}: {out}{err}");
    match reported {
      Some(reported) => assert!(out.contains(reported), "{name}: {out}"),
      None => assert_eq!(out, "", "{name}"),
    }
  }
}

#[test]
fn an_error_is_reported_whatever_the_lints_are() {
  let settings = rules("\"name::maybe-unbound\" = \"off\"\n\"type::maybe-arity\" = \"off\"");
  let root = project("proven", &[("pyproject.toml", &settings), ("app.py", LIKELY_AND_PROVEN)]);
  let (status, out, _) = run(&root, &["check", "."]);
  assert_eq!(status, 1);
  assert!(out.contains("error[type::arity]"), "{out}");
  assert!(!out.contains("maybe-unbound"), "{out}");
}

#[test]
fn json_has_the_level() {
  let settings = rules("\"name::maybe-unbound\" = \"error\"");
  let root = project("json", &[("pyproject.toml", &settings), ("app.py", LIKELY)]);
  let (_, out, _) = run(&root, &["check", "--output-format", "json", "."]);
  let report: serde_json::Value = serde_json::from_str(&out).unwrap();
  assert_eq!(report["diagnostics"][0]["severity"], "error");
  assert_eq!(report["summary"]["errors"], 1);
}

#[test]
fn settings_are_those_of_the_nearest_file_around_the_paths() {
  let off = rules("\"name::maybe-unbound\" = \"off\"");
  let root = project(
    "nearest",
    &[
      ("pyproject.toml", &off),
      ("src/app/one.py", LIKELY),
      // Nothing for duckproof here: the one around it counts.
      ("src/pyproject.toml", "[tool.other]\nkey = 1\n"),
      ("tools/two.py", LIKELY),
      ("tools/pyproject.toml", &rules("\"name::maybe-unbound\" = \"error\"")),
    ],
  );
  let elsewhere = project("elsewhere", &[("empty.py", "")]);
  let one = root.join("src/app/one.py");
  // Wherever it is run from, and for a file or a directory.
  for (directory, path) in [
    (root.as_path(), "src/app/one.py"),
    (root.as_path(), "src"),
    (root.join("src/app").as_path(), "."),
    (elsewhere.as_path(), one.to_str().unwrap()),
  ] {
    let (status, out, err) = run(directory, &["check", path]);
    assert_eq!((status, out.as_str()), (0, ""), "{path}: {err}");
  }
  let (status, _, _) = run(&root, &["check", "tools"]);
  assert_eq!(status, 1);
  // Checked together, they are one project: what is around both counts.
  let (status, out, _) = run(&root, &["check", "src", "tools"]);
  assert_eq!((status, out.as_str()), (0, ""));
}

#[test]
fn settings_that_cannot_be_used_stop_the_check() {
  for (name, settings, says) in [
    ("set-an-error", rules("\"type::arity\" = \"off\""), "`type::arity` is an error"),
    ("no-such-rule", rules("\"type::artiy\" = \"off\""), "there is no rule `type::artiy`"),
    ("no-such-level", rules("\"type::may-fail\" = \"ignore\""), "`ignore` is not a level"),
    ("no-such-setting", "[tool.duckproof]\nlints = {}\n".to_string(), "unknown field `lints`"),
    ("not-toml", "[tool.duckproof\n".to_string(), "TOML parse error"),
  ] {
    let root = project(name, &[("pyproject.toml", &settings), ("app.py", LIKELY)]);
    let (status, out, err) = run(&root, &["check", "."]);
    assert_eq!((status, out.as_str()), (2, ""), "{name}: {err}");
    assert!(err.contains(says) && err.contains("pyproject.toml"), "{name}: {err}");
  }
}
