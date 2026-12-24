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

/// Every call in the checker's list of those that refuse `None` raises `TypeError` in Python, and is an
/// error here, but for a method of an object only a stub says the type of: that is a warning.
#[test]
fn none_is_refused_as_listed() {
  let listed = include_str!("../crates/tycheck/src/infer/library/refuses_none.txt");
  let calls: Vec<&str> = listed
    .lines()
    .filter(|line| !line.is_empty() && !line.starts_with('#'))
    .map(|line| line.split_once(' ').expect("a name and a call").1)
    .collect();
  assert!(calls.len() > 200, "only {} calls found", calls.len());
  let imports = "import array, ast, base64, binascii, calendar, codecs, collections, csv, datetime, decimal, fnmatch, \
    glob, hashlib, heapq, inspect, itertools, json, math, operator, os, pathlib, pickle, random, re, socket, sqlite3, \
    statistics, struct, subprocess, sys, textwrap, time, unicodedata, urllib.parse, weakref, zlib\n";
  let mut silent = Vec::new();
  for call in &calls {
    let result = checker::check_source(&format!("{imports}{call}\n"));
    if !result.diagnostics.sorted().iter().any(|finding| finding.message.contains("raises `TypeError`")) {
      silent.push(*call);
    }
  }
  assert!(silent.is_empty(), "nothing is said of {silent:#?}");
  let script = "import sys, warnings\nwarnings.simplefilter('ignore')\nexec(sys.argv[1])\n\
                for call in sys.argv[2:]:\n    \
                try: eval(call)\n    \
                except TypeError: continue\n    \
                except Exception as error: print(call, repr(error))\n    \
                else: print(call, 'raises nothing')\n";
  let answer = Command::new("uv")
    .args(["run", "--no-project", "python", "-I", "-c", script, imports])
    .args(calls)
    .output();
  let Ok(answer) = answer else {
    eprintln!("skipped: no `uv` to run Python with");
    return;
  };
  let said = String::from_utf8_lossy(&answer.stdout);
  assert!(answer.status.success() && said.trim().is_empty(), "{said}{}", String::from_utf8_lossy(&answer.stderr));
}

/// `main.py` reads what a property of `lib.py` gives: `self.__dict__`, which the getter also keeps, and
/// which is then written to. What is said of the expression that reads it is not said of one the
/// getter runs, though both may be the same number in their files: `main.py` is made longer by a line
/// at a time, so that some length has them meet.
#[test]
fn an_expression_is_not_one_of_another_file() {
  let lib = "class Holder:\n    def __init__(self):\n        self.a = 1\n    @property\n    \
             def view(self):\n        d = self.__dict__\n        KEPT.append(d)\n        return d\nKEPT = []\n";
  let read = "h = lib.Holder()\nprint(h.view['a'])\nlib.KEPT[0]['z'] = 5\nprint(h.z)\n";
  for lines in 0..12 {
    let main = format!("import lib\n{}{read}", "p = 1\n".repeat(lines));
    let files = [("lib.py", lib), ("main.py", main.as_str())];
    let files = files.map(|(path, source)| tycheck::SourceFile { path, source });
    for result in checker::check_project(&files) {
      let errors: Vec<_> = result.diagnostics.sorted().into_iter().filter(|found| found.is_error()).collect();
      assert!(errors.is_empty(), "after {lines} lines: {errors:?}");
    }
  }
}
