//! The last place shown under an error is the line Python raises at: each line under `if input()` in
//! `tests/fixtures/where_it_raises/main.py` is run in Python, and the end of its traceback compared. Where
//! a place is reached "on some paths", it is one of those shown.
//! Python comes from `uv`; without it only that each has such a place is checked.

use std::process::Command;

const MAIN: &str = include_str!("fixtures/where_it_raises/main.py");
const PARTS: &str = include_str!("fixtures/where_it_raises/parts.py");

/// Prints, for each such line, its number and the file and line it raises at.
const SCRIPT: &str = "
import builtins, contextlib, io, os, sys, traceback
os.chdir(sys.argv[1]); sys.path.insert(0, '.'); sys.dont_write_bytecode = True
builtins.input = lambda: False
source = open('main.py').read()
names = {'__name__': 'main'}
exec(compile(source, 'main.py', 'exec'), names)
for number, line in enumerate(source.splitlines(), 1):
    if line.startswith('if input(): '):
        try:
            with contextlib.redirect_stdout(io.StringIO()): exec(line.removeprefix('if input(): '), names)
        except Exception as error:
            last = traceback.extract_tb(error.__traceback__)[-1]
            print(number, os.path.basename(last.filename), last.lineno)
        else: print(number, 'raises nothing')
";

fn line_of(source: &str, at: diagnostics::TextSize) -> usize {
  source[..usize::from(at)].matches('\n').count() + 1
}

#[test]
fn an_error_ends_at_the_line_that_raises() {
  let files = [("main.py", MAIN), ("parts.py", PARTS)];
  let files = files.map(|(path, source)| tycheck::SourceFile { path, source });
  let results = checker::check_project(&files);
  let mut shown = Vec::new();
  for finding in results[0].diagnostics.sorted() {
    let line = line_of(MAIN, finding.span.start());
    let some_paths = finding.labels.iter().position(|label| label.message.ends_with("on some paths"));
    let from = some_paths.unwrap_or(finding.labels.len().saturating_sub(1));
    let places = finding.labels[from..].iter().map(|label| {
      let (file, source) = match &label.file {
        Some(file) => (file.as_str(), PARTS),
        None => ("main.py", MAIN),
      };
      format!("{line} {file} {}", line_of(source, label.span.start()))
    });
    shown.push((line, places.collect::<Vec<_>>()));
  }
  let cases = MAIN.lines().filter(|line| line.starts_with("if input(): ")).count();
  assert_eq!(shown.len(), cases, "one error for each line: {shown:#?}");

  let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/where_it_raises");
  let answer = Command::new("uv")
    .args(["run", "--no-project", "python", "-I", "-c", SCRIPT, directory])
    .output();
  let Ok(answer) = answer else {
    eprintln!("skipped: no `uv` to run Python with");
    return;
  };
  let raised = String::from_utf8_lossy(&answer.stdout);
  assert!(answer.status.success(), "{}", String::from_utf8_lossy(&answer.stderr));
  assert_eq!(raised.lines().count(), cases, "{raised}");
  for ((line, places), raised) in shown.iter().zip(raised.lines()) {
    assert!(places.iter().any(|place| place == raised), "line {line}: Python raises at {raised}, shown {places:?}");
  }
  let certain = shown.iter().filter(|(_, places)| places.len() == 1).count();
  assert!(certain >= cases - 3, "{shown:#?}");
}
