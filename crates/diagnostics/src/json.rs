//! JSON form of diagnostics, for scripts and tools. Lines and columns are 1-based; columns count
//! characters; `end` is exclusive.

use serde::Serialize;

use crate::{DiagnosticBundle, LineIndex, TextRange};

#[derive(Debug, Serialize)]
pub struct JsonDiagnostic {
  pub file: String,
  pub code: String,
  /// `"error"`, `"warning"` or `"info"`.
  pub severity: &'static str,
  pub message: String,
  pub range: JsonRange,
  /// Other locations that explain the diagnostic (e.g. where a constraint came from).
  pub related: Vec<JsonRelated>,
  pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct JsonRelated {
  pub file: String,
  pub message: String,
  pub range: JsonRange,
}

#[derive(Debug, Serialize)]
pub struct JsonRange {
  pub start: JsonPosition,
  pub end: JsonPosition,
}

#[derive(Debug, Serialize)]
pub struct JsonPosition {
  pub line: usize,
  pub column: usize,
}

fn json_range(index: &LineIndex<'_>, span: TextRange) -> JsonRange {
  let position = |offset| {
    let (line, column) = index.line_column(offset);
    JsonPosition { line, column }
  };
  JsonRange {
    start: position(span.start()),
    end: position(span.end()),
  }
}

/// Every diagnostic of one file, in source order. `file` is the path to report.
pub fn json_diagnostics(
  source: &str,
  bundle: &DiagnosticBundle,
  file: &str,
) -> Vec<JsonDiagnostic> {
  let index = LineIndex::new(source);
  bundle
    .sorted()
    .into_iter()
    .map(|d| JsonDiagnostic {
      file: file.to_string(),
      code: d.code.clone(),
      severity: d.severity.as_str(),
      message: d.message.clone(),
      range: json_range(&index, d.span),
      related: d
        .labels
        .iter()
        .map(|label| JsonRelated {
          file: file.to_string(),
          message: label.message.clone(),
          range: json_range(&index, label.span),
        })
        .collect(),
      notes: d.notes.clone(),
    })
    .collect()
}
