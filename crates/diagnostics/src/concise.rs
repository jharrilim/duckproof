//! One line per diagnostic, for agents, scripts and editors:
//!
//! ```text
//! path:line:column: severity[code]: message
//! ```
//!
//! Secondary labels and notes follow on the same line, so everything about a diagnostic can be
//! read (or grepped) without a second lookup.

use std::fmt::Write;

use crate::{DiagnosticBundle, LineIndex};

/// Renders every diagnostic in source order, one per line. `file` is the path to print.
pub fn emit_concise_string(source: &str, bundle: &DiagnosticBundle, file: &str) -> String {
  let index = LineIndex::new(source);
  let mut out = String::new();
  for d in bundle.sorted() {
    let (line, column) = index.line_column(d.span.start());
    write!(
      out,
      "{file}:{line}:{column}: {}[{}]: {}",
      d.severity.as_str(),
      d.code,
      d.message
    )
    .unwrap();
    for label in &d.labels {
      let (line, column) = index.line_column(label.span.start());
      write!(out, "; {file}:{line}:{column}: {}", label.message).unwrap();
    }
    for note in &d.notes {
      write!(out, "; note: {note}").unwrap();
    }
    out.push('\n');
  }
  out
}
