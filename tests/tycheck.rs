//! End-to-end checks over `tests/fixtures/*.py`, snapshotting the human-readable diagnostics.

use diagnostics::{HumanEmitConfig, emit_human_string};
use tycheck::{Ty, check_source};

fn diagnostics_for(fixture: &str) -> String {
  let path = format!("{}/tests/fixtures/{fixture}", env!("CARGO_MANIFEST_DIR"));
  let source = std::fs::read_to_string(&path).unwrap();
  let result = check_source(&source);
  let cfg = HumanEmitConfig {
    colors: false,
    file_label: fixture.to_string(),
  };
  emit_human_string(&source, &result.diagnostics, &cfg)
}

#[test]
fn slope() {
  insta::assert_snapshot!(diagnostics_for("slope.py"));
}

#[test]
fn values() {
  insta::assert_snapshot!(diagnostics_for("values.py"));
}

#[test]
fn attributes() {
  insta::assert_snapshot!(diagnostics_for("attributes.py"));
}

#[test]
fn flow() {
  insta::assert_snapshot!(diagnostics_for("flow.py"));
}

#[test]
fn syntax_error() {
  insta::assert_snapshot!(diagnostics_for("syntax_error.py"));
}

#[test]
fn literals_are_value_types() {
  let result = check_source("x = 1\ny = 'a'\nz = None\n");
  assert!(result.diagnostics.is_empty());
  assert_eq!(result.globals["x"], Ty::Int(Some(1)));
  assert_eq!(result.globals["y"], Ty::Str(Some("a".to_string())));
  assert_eq!(result.globals["z"], Ty::None);
}

#[test]
fn calls_evaluate_with_argument_values() {
  let result = check_source("def add(a, b):\n    return a + b\n\nthree = add(1, 2)\n");
  assert!(result.diagnostics.is_empty());
  assert_eq!(result.globals["three"], Ty::Int(Some(3)));
}

#[test]
fn unsupported_syntax_is_unknown_not_an_error() {
  let result = check_source("import os\nxs = [n for n in range(3)]\n");
  assert!(result.diagnostics.is_empty());
  assert_eq!(result.globals["xs"], Ty::Unknown);
}
