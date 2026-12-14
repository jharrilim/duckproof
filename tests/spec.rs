//! Conformance with the Python language reference.
//!
//! `tests/fixtures/spec` holds programs organized by section of the reference: a file, or a
//! directory with a `main.py` and the modules it imports. Each `reveal_type` in a program (in
//! `main.py` for a directory) carries what Python determines there, as a comment:
//!
//! ```python
//! reveal_type(d.shared)  # expect: Literal["base"]
//! ```
//!
//! The test compares the checker's answer with each one, and records in a snapshot which it
//! matches, which it leaves unknown (`Unknown` in it), and which it knows less exactly (`bool`
//! for `Literal[True]`, a wider union): the snapshot is the conformance report, and a change to it shows what a change to the checker
//! did. Python itself (`tests/ground_truth.py`) then runs each program twice over: once to
//! confirm every expectation, and once to confirm what the checker said. Only a disagreement
//! with Python fails the test.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use diagnostics::{LineIndex, Severity};
use serde_json::{Value, json};
use tycheck::{SourceFile, check_project, check_source};

/// A program of the suite: its name, the file that runs, and for a directory, its root and
/// every file in it (relative to the root, the running one first).
struct Program {
  name: String,
  main: PathBuf,
  project: Option<(PathBuf, Vec<String>)>,
}

fn programs() -> Vec<Program> {
  let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spec");
  let mut entries: Vec<PathBuf> = std::fs::read_dir(&root)
    .unwrap()
    .map(|entry| entry.unwrap().path())
    .collect();
  entries.sort();
  let mut programs = Vec::new();
  for path in entries {
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    if path.is_dir() {
      let mut files = Vec::new();
      python_files(&path, &path, &mut files);
      files.sort();
      // The program's own file goes last: every other file nothing imports is a program of
      // its own (9.1), which may run before it, and must leave nothing of what it did here.
      files.retain(|file| file != "main.py");
      files.push("main.py".to_string());
      programs.push(Program {
        name,
        main: path.join("main.py"),
        project: Some((path, files)),
      });
    } else if name.ends_with(".py") {
      programs.push(Program {
        name,
        main: path,
        project: None,
      });
    }
  }
  programs
}

fn python_files(root: &Path, directory: &Path, out: &mut Vec<String>) {
  for entry in std::fs::read_dir(directory).unwrap() {
    let path = entry.unwrap().path();
    if path.is_dir() {
      python_files(root, &path, out);
    } else if path.extension().is_some_and(|extension| extension == "py") {
      let relative = path.strip_prefix(root).unwrap();
      out.push(relative.to_str().unwrap().replace('\\', "/"));
    }
  }
}

/// What the checker says about the program's running file: the type revealed on each line,
/// and the lines with an error.
fn checker_claims(program: &Program) -> (Vec<(usize, String)>, Vec<usize>) {
  let source = std::fs::read_to_string(&program.main).unwrap();
  let diagnostics = match &program.project {
    None => check_source(&source).diagnostics,
    Some((root, files)) => {
      let sources: Vec<String> = files
        .iter()
        .map(|file| std::fs::read_to_string(root.join(file)).unwrap())
        .collect();
      let inputs: Vec<SourceFile<'_>> = files
        .iter()
        .zip(&sources)
        .map(|(path, source)| SourceFile { path, source })
        .collect();
      let mut checked = check_project(&inputs);
      checked.swap_remove(files.len() - 1).diagnostics
    }
  };
  let lines = LineIndex::new(&source);
  let mut reveals = Vec::new();
  let mut errors = Vec::new();
  for diagnostic in diagnostics.sorted() {
    let (line, _) = lines.line_column(diagnostic.span.start());
    if diagnostic.code == "reveal::type" {
      let shown = diagnostic
        .message
        .strip_prefix("revealed type: `")
        .and_then(|rest| rest.strip_suffix('`'))
        .expect("a revealed type");
      reveals.push((line as usize, shown.to_string()));
    } else if diagnostic.severity == Severity::Error {
      errors.push(line as usize);
    }
  }
  (reveals, errors)
}

/// The `# expect:` on each line of the program's running file.
fn expectations(program: &Program) -> Vec<(usize, String)> {
  let source = std::fs::read_to_string(&program.main).unwrap();
  source
    .lines()
    .enumerate()
    .filter_map(|(index, line)| {
      let (_, expected) = line.split_once("# expect: ")?;
      Some((index + 1, expected.trim().to_string()))
    })
    .collect()
}

/// An entry for `tests/ground_truth.py`: what is claimed of the program.
fn entry(program: &Program, reveals: &[(usize, String)], errors: &[usize]) -> Value {
  let reveals: Vec<Value> = reveals
    .iter()
    .map(|(line, ty)| json!({ "line": line, "type": ty }))
    .collect();
  let mut entry = json!({ "path": program.main, "reveals": reveals, "errors": errors });
  if let Some((root, _)) = &program.project {
    entry["root"] = json!(root);
  }
  entry
}

#[test]
fn conformance_with_the_language_reference() {
  let programs = programs();
  assert!(!programs.is_empty(), "no programs in tests/fixtures/spec");

  let mut report = String::new();
  let (mut matched, mut unknown, mut wider) = (0, 0, 0);
  let mut entries = Vec::new();
  for program in &programs {
    let (reveals, errors) = checker_claims(program);
    let expected = expectations(program);
    report.push_str(&format!("{}\n", program.name));
    for (line, expected) in &expected {
      let said = reveals
        .iter()
        .find(|(at, _)| at == line)
        .map_or("(nothing)", |(_, ty)| ty.as_str());
      let status = if said == expected {
        matched += 1;
        "ok     "
      } else if said.contains("Unknown") || said == "(nothing)" {
        unknown += 1;
        "unknown"
      } else {
        wider += 1;
        "wider  "
      };
      if said == expected {
        report.push_str(&format!("  {line:>4} {status} {expected}\n"));
      } else {
        report.push_str(&format!(
          "  {line:>4} {status} {expected}  (checker: {said})\n"
        ));
      }
    }
    for (line, _) in &reveals {
      assert!(
        expected.iter().any(|(at, _)| at == line),
        "{}:{line}: a reveal_type with no `# expect:`",
        program.name
      );
    }
    entries.push(entry(program, &expected, &[]));
    entries.push(entry(program, &reveals, &errors));
  }
  let total = matched + unknown + wider;
  let summary = format!(
    "{matched} of {total} as Python has them; {unknown} unknown; {wider} known less exactly\n"
  );
  println!("{summary}");
  insta::assert_snapshot!(format!("{summary}\n{report}"));

  // Python confirms the expectations and what the checker said.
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
  let counts = &outcome["counts"];
  assert_eq!(
    counts["revealed"], counts["revealed_seen"],
    "Python did not reach every reveal_type"
  );
  let problems: Vec<String> = outcome["problems"]
    .as_array()
    .unwrap()
    .iter()
    .map(|problem| {
      let text = |key: &str| problem[key].as_str().unwrap_or("").to_string();
      format!(
        "{}:{}: {}: claimed `{}`, Python {}",
        text("path"),
        problem["line"],
        text("kind"),
        text("checker"),
        text("python"),
      )
    })
    .collect();
  assert!(
    problems.is_empty(),
    "{} disagreement(s) with Python:\n{}",
    problems.len(),
    problems.join("\n")
  );
}
