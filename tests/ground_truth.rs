//! Checks the checker against Python itself.
//!
//! The snapshot tests record what the checker says; this one asks whether it is true. Every
//! single-file fixture is run in real Python (`tests/ground_truth.py`), and each type the
//! checker reveals has to admit the value Python has at that point, and each error it reports
//! has to be on a statement that does raise.
//!
//! Python comes from `uv`. Without `uv` on the path the test is skipped, with a note.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use diagnostics::{LineIndex, Rule};
use serde_json::{Value, json};

/// Fixtures that are not programs to run: one that does not parse.
const NOT_RUN: &[&str] = &["syntax_error.py", "py2_except.py", "py2_dict_methods.py", "py2_iterators.py"];

fn fixtures() -> Vec<PathBuf> {
  let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
  let mut files = Vec::new();
  for directory in [root.clone(), root.join("review")] {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(directory)
      .unwrap()
      .map(|entry| entry.unwrap().path())
      .filter(|path| path.extension().is_some_and(|extension| extension == "py"))
      .filter(|path| {
        let name = path.file_name().unwrap().to_str().unwrap();
        !NOT_RUN.contains(&name)
      })
      .collect();
    entries.sort();
    files.extend(entries);
  }
  files
}

/// What the checker says about one fixture: the type revealed on each line, and the lines
/// with an error.
fn claims(path: &Path) -> Value {
  let source = std::fs::read_to_string(path).unwrap();
  let result = checker::check_source(&source);
  let lines = LineIndex::new(&source);
  let mut reveals = Vec::new();
  let mut errors = Vec::new();
  for diagnostic in result.diagnostics.sorted() {
    let (line, _) = lines.line_column(diagnostic.span.start());
    if diagnostic.rule == Rule::RevealType {
      // A type taken on trust from an annotation is not a claim about what Python has there.
      if diagnostic
        .notes
        .iter()
        .any(|note| note.starts_with("declared:"))
      {
        continue;
      }
      let shown = diagnostic
        .message
        .strip_prefix("revealed type: `")
        .and_then(|rest| rest.strip_suffix('`'))
        .expect("a revealed type");
      reveals.push(json!({ "line": line, "type": shown }));
    } else if diagnostic.is_error() {
      errors.push(line);
    }
  }
  json!({ "path": path, "reveals": reveals, "errors": errors })
}

#[test]
fn what_the_checker_says_is_true_in_python() {
  let entries: Vec<Value> = fixtures().iter().map(|path| claims(path)).collect();
  let checked = entries.len();
  assert!(checked > 60, "only {checked} fixtures found");

  let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ground_truth.py");
  let spawned = Command::new("uv")
    .args(["run", "--no-project", "python", "-I"])
    .arg(&script)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn();
  let mut python = match spawned {
    Ok(python) => python,
    Err(error) => {
      eprintln!("skipped: could not run Python through `uv` ({error})");
      return;
    }
  };
  let input = serde_json::to_vec(&entries).unwrap();
  python.stdin.take().unwrap().write_all(&input).unwrap();
  let output = python.wait_with_output().unwrap();
  assert!(
    output.status.success(),
    "the Python side failed:\n{}",
    String::from_utf8_lossy(&output.stderr)
  );

  let outcome: Value = serde_json::from_slice(&output.stdout).unwrap();
  let problems = outcome["problems"].as_array().unwrap();
  let count = |key: &str| outcome["counts"][key].as_u64().unwrap();
  let (revealed, revealed_seen) = (count("revealed"), count("revealed_seen"));
  let (errors, errors_seen) = (count("errors"), count("errors_seen"));
  println!(
    "{checked} fixtures: Python saw {revealed_seen} of {revealed} revealed types and \
     {errors_seen} of {errors} errors"
  );
  // The rest are on paths a run does not take, or past where one stops. If this share falls,
  // the test is checking less than it looks.
  assert!(
    revealed_seen * 10 >= revealed * 8,
    "Python only got to {revealed_seen} of {revealed} revealed types"
  );
  let report: Vec<String> = problems
    .iter()
    .map(|problem| {
      let text = |key: &str| problem[key].as_str().unwrap_or("").to_string();
      let path = text("path");
      let name = path.rsplit("tests/fixtures/").next().unwrap_or(&path);
      format!(
        "{name}:{}: {}: checker `{}`, Python {}",
        problem["line"],
        text("kind"),
        text("checker"),
        text("python"),
      )
    })
    .collect();
  assert!(
    report.is_empty(),
    "{} disagreement(s) with Python in {checked} fixtures:\n{}",
    report.len(),
    report.join("\n")
  );
}
