//! Builds the standard library stubs in `typeshed/stdlib` into the binary: writes, for the
//! crate to include, a table of every stub's path and contents.

use std::fs;
use std::path::{Path, PathBuf};

fn main() {
  let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("typeshed/stdlib");
  println!("cargo:rerun-if-changed={}", root.display());
  let mut files = Vec::new();
  collect(&root, &mut files);
  files.sort();

  let mut table = String::from("pub(crate) static STDLIB_STUBS: &[(&str, &str)] = &[\n");
  for file in &files {
    let relative = file
      .strip_prefix(&root)
      .expect("under the root")
      .to_string_lossy()
      .replace('\\', "/");
    table.push_str(&format!(
      "  ({relative:?}, include_str!({:?})),\n",
      file.display().to_string()
    ));
  }
  table.push_str("];\n");
  let out = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo")).join("stubs.rs");
  fs::write(out, table).expect("writable");
}

fn collect(directory: &Path, files: &mut Vec<PathBuf>) {
  let Ok(entries) = fs::read_dir(directory) else {
    return;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    if path.is_dir() {
      collect(&path, files);
    } else if path.extension().is_some_and(|extension| extension == "pyi") {
      files.push(path);
    }
  }
}
