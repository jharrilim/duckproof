//! The programs in `tests/fixtures/working.txt`, which run to the end in Python: an error on one is a
//! false one.
//!
//! A program that starts with `# Reported all the same` is one the checker reports by choice, for the
//! reason the line gives. Python comes from `uv`; without it only the checker is asked.

use std::process::Command;

/// Each program's name and source.
fn programs() -> Vec<(&'static str, &'static str)> {
  let parts = include_str!("fixtures/working.txt").split("\n# ==== ").skip(1);
  let found: Vec<_> = parts.map(|part| part.split_once('\n').expect("a program after its name")).collect();
  assert!(found.len() > 90, "only {} programs found", found.len());
  found
}

#[test]
fn nothing_is_an_error_in_a_program_that_works() {
  let mut wrong = Vec::new();
  for (name, source) in programs() {
    let result = checker::check_source(source);
    let sorted = result.diagnostics.sorted();
    let found = sorted.iter().filter(|finding| finding.is_error());
    let found: Vec<String> = found.map(|finding| format!("{name}: {}", finding.message)).collect();
    if !source.starts_with("# Reported all the same") {
      wrong.extend(found);
    } else if found.is_empty() {
      wrong.push(format!("{name}: no longer reported: its first line can go"));
    }
  }
  assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_programs_do_work() {
  // Each is run as a program of its own, all by one process; what they print is passed over.
  let directory = std::env::temp_dir().join(format!("duckproof-working-{}", std::process::id()));
  std::fs::create_dir_all(&directory).unwrap();
  let mut files = Vec::new();
  for (name, source) in programs() {
    let file = directory.join(format!("{name}.py"));
    std::fs::write(&file, source).unwrap();
    files.push(file);
  }
  let script = "import contextlib, io, runpy, sys\n\
                for path in sys.argv[1:]:\n    \
                try:\n        \
                with contextlib.redirect_stdout(io.StringIO()): runpy.run_path(path, run_name='__main__')\n    \
                except Exception as error: print(path, repr(error))\n";
  let answer = Command::new("uv")
    .args(["run", "--no-project", "python", "-I", "-c", script])
    .args(files)
    .output();
  std::fs::remove_dir_all(&directory).unwrap();
  let Ok(answer) = answer else {
    eprintln!("skipped: no `uv` to run Python with");
    return;
  };
  let said = String::from_utf8_lossy(&answer.stdout);
  assert!(answer.status.success() && said.trim().is_empty(), "{said}{}", String::from_utf8_lossy(&answer.stderr));
}
