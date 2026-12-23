//! Programs that run to the end in Python, each written because it sets, asks for or hides an
//! attribute in some way the checker could miss. An error on one is a false one.
//!
//! A program whose first line says `# Reported all the same` is one the checker reports by choice,
//! for the reason the line gives. Python comes from `uv`; without it only the checker is asked.

use std::path::{Path, PathBuf};
use std::process::Command;

fn programs() -> Vec<PathBuf> {
  let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/working");
  let mut found: Vec<PathBuf> = std::fs::read_dir(root).unwrap().map(|entry| entry.unwrap().path()).collect();
  found.retain(|path| path.extension().is_some_and(|extension| extension == "py"));
  found.sort();
  assert!(found.len() > 90, "only {} programs found", found.len());
  found
}

#[test]
fn nothing_is_an_error_in_a_program_that_works() {
  let mut wrong = Vec::new();
  for path in programs() {
    let source = std::fs::read_to_string(&path).unwrap();
    let result = checker::check_source(&source);
    let found: Vec<String> = result
      .diagnostics
      .sorted()
      .iter()
      .filter(|finding| finding.is_error())
      .map(|finding| format!("{}: {}", path.display(), finding.message))
      .collect();
    if !source.starts_with("# Reported all the same") {
      wrong.extend(found);
    } else if found.is_empty() {
      wrong.push(format!("{}: no longer reported: its first line can go", path.display()));
    }
  }
  assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_programs_do_work() {
  // One process for them all: each is run as a program of its own in it, and what it prints is
  // passed over.
  let script = "import contextlib, io, runpy, sys\n\
                for path in sys.argv[1:]:\n    \
                try:\n        \
                with contextlib.redirect_stdout(io.StringIO()): runpy.run_path(path, run_name='__main__')\n    \
                except Exception as error: print(path, repr(error))\n";
  let answer = Command::new("uv")
    .args(["run", "--no-project", "python", "-I", "-c", script])
    .args(programs())
    .output();
  let Ok(answer) = answer else {
    eprintln!("skipped: no `uv` to run Python with");
    return;
  };
  let said = String::from_utf8_lossy(&answer.stdout);
  assert!(answer.status.success() && said.trim().is_empty(), "{said}{}", String::from_utf8_lossy(&answer.stderr));
}
