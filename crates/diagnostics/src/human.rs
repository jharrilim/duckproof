//! Human-readable (rustc-style) rendering of a [`DiagnosticBundle`].

use std::ops::Range;

use ariadne::{Config, IndexType, Label, Report, ReportKind};

use crate::{DiagnosticBundle, Severity, SourceMap, TextRange};

pub struct HumanEmitConfig {
  pub colors: bool,
  /// Path of the file the diagnostics are for, as it is named in the source map.
  pub file_label: String,
}

fn byte_range(span: TextRange) -> Range<usize> {
  span.start().into()..span.end().into()
}

/// Renders every diagnostic of one file in source order. `sources` holds that file and any
/// other a diagnostic points into.
pub fn emit_human_string(
  sources: &SourceMap,
  bundle: &DiagnosticBundle,
  cfg: &HumanEmitConfig,
) -> String {
  let file = cfg.file_label.clone();
  let config = Config::default()
    .with_color(cfg.colors)
    .with_index_type(IndexType::Byte);
  let mut cache = ariadne::sources(
    sources
      .iter()
      .map(|(path, source)| (path.clone(), source.as_str())),
  );

  let mut out = Vec::new();
  for d in bundle.sorted() {
    let kind = match d.severity() {
      Severity::Error => ReportKind::Error,
      Severity::Warning => ReportKind::Warning,
      Severity::Information => ReportKind::Advice,
    };
    let mut report = Report::build(kind, (file.clone(), byte_range(d.span)))
      .with_config(config)
      .with_code(d.rule.code())
      .with_message(&d.message)
      .with_label(Label::new((file.clone(), byte_range(d.span))).with_message(&d.message));
    for label in &d.labels {
      let label_file = label.file.clone().unwrap_or_else(|| file.clone());
      // A label into a file we have no source for cannot be drawn.
      if sources.contains_key(&label_file) {
        report = report.with_label(
          Label::new((label_file, byte_range(label.span))).with_message(&label.message),
        );
      }
    }
    for note in &d.notes {
      report = report.with_note(note);
    }
    report
      .finish()
      .write(&mut cache, &mut out)
      .expect("writing to a Vec cannot fail");
  }
  String::from_utf8(out).expect("ariadne emits valid UTF-8")
}
