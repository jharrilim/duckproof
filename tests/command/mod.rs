//! Runs the command as a user would, in directories made for the test.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A new directory for one test, holding `files`.
pub fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
  let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(env!("CARGO_CRATE_NAME")).join(name);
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

/// Runs duckproof in `directory`: its exit code, what it prints and what it says beside that.
pub fn run(directory: &Path, args: &[&str]) -> (i32, String, String) {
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
