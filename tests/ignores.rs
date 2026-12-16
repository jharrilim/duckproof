//! `# duckproof: ignore[rule] reason`, by running the command as a user would.

mod command;

use command::{project, run};

const TWO: &str = "def two(a, b):\n    return a\n\n\n";

/// What `check` says of `code`, which comes after `def two(a, b)`: its exit code, and the place
/// and code of each finding, `line[rule]`.
fn found(name: &str, settings: &str, code: &str) -> (i32, Vec<String>, String) {
  let root = project(
    name,
    &[("pyproject.toml", settings), ("app.py", &format!("{TWO}{code}"))],
  );
  let (status, out, err) = run(&root, &["check", "--output-format", "json", "."]);
  let report: serde_json::Value = serde_json::from_str(&out).unwrap();
  let findings = report["diagnostics"].as_array().unwrap();
  let found = findings
    .iter()
    .map(|finding| {
      let line = finding["range"]["start"]["line"].as_u64().unwrap();
      format!("{line}[{}]", finding["code"].as_str().unwrap())
    })
    .collect();
  (status, found, err)
}

#[test]
fn an_ignore_is_for_the_rules_it_names_on_its_line() {
  let (status, out, err) = found(
    "line",
    "",
    "two(1)  # duckproof: ignore[type::missing-argument] shown to fail\ntwo(1)\n",
  );
  assert_eq!((status, out), (1, vec!["6[type::missing-argument]".to_string()]), "{err}");
  assert!(err.contains("found 1 error(s), ignored 1 finding(s)"), "{err}");
}

#[test]
fn a_call_over_lines_is_ignored_at_its_first_or_its_last() {
  for (name, code) in [
    ("first", "two(  # duckproof: ignore[type::missing-argument] why\n    1,\n)\n"),
    ("last", "two(\n    1,\n)  # duckproof: ignore[type::missing-argument] why\n"),
  ] {
    assert_eq!(found(name, "", code).1, Vec::<String>::new(), "{name}");
  }
}

#[test]
fn what_an_ignore_is_not_needed_for_is_reported() {
  // All of it, and one rule of two.
  for (name, code) in [
    ("unused", "two(1, 2)  # duckproof: ignore[type::missing-argument] was wrong once\n"),
    ("half", "two(1)  # duckproof: ignore[type::missing-argument, type::arity] why\n"),
  ] {
    let (status, out, _) = found(name, "", code);
    assert_eq!((status, out), (0, vec!["5[ignore::unused]".to_string()]), "{name}");
  }
  // A lint the project turned off is still what the comment is about.
  let off = "[tool.duckproof.rules]\n\"name::maybe-unbound\" = \"off\"\n";
  let lint = "def pick(kind):\n    if kind:\n        found = 1\n    return found  # duckproof: ignore[name::maybe-unbound] why\n";
  assert_eq!(found("off", off, lint).1, Vec::<String>::new());
  // Not checked, where the file does not parse: nothing is known of what is not needed.
  let broken = "two(1, 2)  # duckproof: ignore[type::missing-argument] why\ndef (:\n";
  let (_, out, _) = found("broken", "", broken);
  assert!(!out.iter().any(|found| found.contains("ignore::")), "{out:?}");
}

#[test]
fn an_ignore_that_is_not_complete_ignores_nothing() {
  for (name, comment) in [
    ("no-rule", "# duckproof: ignore this is wrong"),
    ("no-reason", "# duckproof: ignore[type::missing-argument]"),
    ("no-such-rule", "# duckproof: ignore[missing-argument] why"),
    ("not-itself", "# duckproof: ignore[ignore::invalid] why"),
  ] {
    let (status, mut out, _) = found(name, "", &format!("two(1)  {comment}\n"));
    out.sort();
    assert_eq!(
      (status, out),
      (1, vec!["5[ignore::invalid]".to_string(), "5[type::missing-argument]".to_string()]),
      "{name}"
    );
  }
}

#[test]
fn text_in_a_string_is_not_a_comment() {
  let code = "text = \"\"\"\ntwo(1)  # duckproof: ignore[type::arity]\n\"\"\"\n";
  assert_eq!(found("string", "", code).1, Vec::<String>::new());
}

/// A function with an annotated parameter, for what rests on it.
const SEND: &str = "import typing\n\n\ndef send(n: int):\n    return n\n\n\n";

/// The findings in `code`, which comes after `typing` and `send`, and how many were ignored.
fn found_typed(name: &str, before: &str, code: &str) -> (Vec<String>, u64) {
  let root = project(name, &[("app.py", &format!("{before}{SEND}{code}"))]);
  let (_, out, _) = run(&root, &["check", "--output-format", "json", "."]);
  let report: serde_json::Value = serde_json::from_str(&out).unwrap();
  let findings = report["diagnostics"].as_array().unwrap();
  let codes = findings.iter().map(|finding| finding["code"].as_str().unwrap().to_string());
  (codes.collect(), report["summary"]["ignored"].as_u64().unwrap())
}

#[test]
fn a_type_ignore_is_for_what_rests_on_type_information() {
  // An annotation, and what typeshed's stubs say a module or an object has, whatever the
  // comment names.
  for (name, code, comment) in [
    ("argument", "send('a')@\n", "# type: ignore"),
    ("codes", "send('a')@\n", "# type: ignore[arg-type, misc]"),
    ("assigned", "n: int = None@\n", "# type: ignore[assignment]"),
    ("module", "typing._eval_type@\n", "# noqa  # type: ignore[attr-defined]"),
    ("name", "from typing import _UnionGenericAlias@\n", "# type: ignore"),
    ("object", "def of(s: str):\n    return s.uper()@\n", "# type: ignore"),
    ("over-lines", "send(\n    'a'@\n)\n", "# type: ignore"),
  ] {
    let without = found_typed(&format!("types-{name}-without"), "", &code.replace('@', ""));
    assert_eq!((without.0.len(), without.1), (1, 0), "{name}");
    let with = found_typed(&format!("types-{name}"), "", &code.replace('@', &format!("  {comment}")));
    assert_eq!(with, (vec![], 1), "{name}");
  }
}

#[test]
fn a_type_ignore_is_not_for_anything_else() {
  for (name, code, rule) in [
    // Proven, whatever is declared.
    ("error", "send()  # type: ignore[call-arg]\n", "type::missing-argument"),
    // Not said by type checkers of what is declared.
    (
      "unbound",
      "def pick(kind):\n    if kind:\n        found = 1\n    return found  # type: ignore\n",
      "name::maybe-unbound",
    ),
    ("other-line", "# type: ignore\nsend('a')\n", "type::annotation"),
    ("string", "text = '''\n# type: ignore'''; send('a')\n", "type::annotation"),
  ] {
    assert_eq!(found_typed(&format!("types-not-{name}"), "", code), (vec![rule.to_string()], 0), "{code}");
  }
  // Nothing is said of one that is not needed: another checker may need it.
  assert_eq!(found_typed("types-unused", "", "send(1)  # type: ignore\n"), (vec![], 0));
}

#[test]
fn a_bare_type_ignore_before_any_code_is_for_the_file() {
  let code = "send('a')\nsend()\n";
  let proven = vec!["type::missing-argument".to_string()];
  assert_eq!(found_typed("types-file", "#!/usr/bin/env python\n# type: ignore\n\n", code), (proven, 1));
  let both = vec!["type::annotation".to_string(), "type::missing-argument".to_string()];
  for (name, before) in [
    ("codes", "# type: ignore[arg-type]\n"),
    ("docstring", "\"\"\"What this is.\"\"\"\n# type: ignore\n"),
  ] {
    assert_eq!(found_typed(&format!("types-file-{name}"), before, code), (both.clone(), 0), "{name}");
  }
}
