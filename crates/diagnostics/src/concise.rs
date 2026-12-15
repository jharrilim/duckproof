//! One line per diagnostic, for agents, scripts and editors:
//!
//! ```text
//! path:line:column: severity[code]: message
//! ```
//!
//! Secondary labels and notes follow on the same line, so everything about a diagnostic can be
//! read (or grepped) without a second lookup.

use std::fmt::Write;

use crate::{DiagnosticBundle, LineIndex, SourceMap};

/// Renders every diagnostic of `file` in source order, one per line. `sources` holds that file
/// and any other a diagnostic points into.
pub fn emit_concise_string(sources: &SourceMap, file: &str, bundle: &DiagnosticBundle) -> String {
  let source = sources.get(file).map_or("", String::as_str);
  let index = LineIndex::new(source);
  let mut out = String::new();
  for d in bundle.sorted() {
    let (line, column) = index.line_column(d.span.start());
    write!(
      out,
      "{file}:{line}:{column}: {}[{}]: {}",
      d.severity().as_str(),
      d.rule,
      d.message
    )
    .unwrap();
    for label in &d.labels {
      let label_file = label.file.as_deref().unwrap_or(file);
      match sources.get(label_file) {
        Some(source) => {
          let (line, column) = LineIndex::new(source).line_column(label.span.start());
          write!(out, "; {label_file}:{line}:{column}: {}", label.message).unwrap();
        }
        None => write!(out, "; {label_file}: {}", label.message).unwrap(),
      }
    }
    for note in &d.notes {
      write!(out, "; note: {note}").unwrap();
    }
    out.push('\n');
  }
  out
}
