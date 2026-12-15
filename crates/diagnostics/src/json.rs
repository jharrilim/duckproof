//! JSON form of diagnostics, for scripts and tools. Lines and columns are 1-based; columns count
//! characters; `end` is exclusive.

use serde::Serialize;

use crate::{DiagnosticBundle, LineIndex, SourceMap, TextRange};

#[derive(Debug, Serialize)]
pub struct JsonDiagnostic {
  pub file: String,
  pub code: &'static str,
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

/// Every diagnostic of `file`, in source order. `sources` holds that file and any other a
/// diagnostic points into.
pub fn json_diagnostics(
  sources: &SourceMap,
  file: &str,
  bundle: &DiagnosticBundle,
) -> Vec<JsonDiagnostic> {
  let source = sources.get(file).map_or("", String::as_str);
  let index = LineIndex::new(source);
  bundle
    .sorted()
    .into_iter()
    .map(|d| JsonDiagnostic {
      file: file.to_string(),
      code: d.rule.code(),
      severity: d.severity().as_str(),
      message: d.message.clone(),
      range: json_range(&index, d.span),
      related: d
        .labels
        .iter()
        .map(|label| {
          let label_file = label.file.as_deref().unwrap_or(file);
          let label_source = sources.get(label_file).map_or("", String::as_str);
          JsonRelated {
            file: label_file.to_string(),
            message: label.message.clone(),
            range: json_range(&LineIndex::new(label_source), label.span),
          }
        })
        .collect(),
      notes: d.notes.clone(),
    })
    .collect()
}
