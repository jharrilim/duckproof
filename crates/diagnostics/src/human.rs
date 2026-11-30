//! Human-readable (rustc-style) rendering of a [`DiagnosticBundle`].

use std::ops::Range;

use ariadne::{Config, IndexType, Label, Report, ReportKind, Source};

use crate::{DiagnosticBundle, Severity, TextRange};

pub struct HumanEmitConfig {
  pub colors: bool,
  pub file_label: String,
}

fn byte_range(span: TextRange) -> Range<usize> {
  span.start().into()..span.end().into()
}

/// Renders every diagnostic in source order against `source`.
pub fn emit_human_string(source: &str, bundle: &DiagnosticBundle, cfg: &HumanEmitConfig) -> String {
  let file = cfg.file_label.as_str();
  let config = Config::default()
    .with_color(cfg.colors)
    .with_index_type(IndexType::Byte);

  let mut items: Vec<_> = bundle.items.iter().collect();
  items.sort_by_key(|d| (d.span.start(), d.span.end()));

  let mut out = Vec::new();
  for d in items {
    let kind = match d.severity {
      Severity::Error => ReportKind::Error,
      Severity::Warning => ReportKind::Warning,
      Severity::Information => ReportKind::Advice,
    };
    let mut report = Report::build(kind, (file, byte_range(d.span)))
      .with_config(config)
      .with_code(&d.code)
      .with_message(&d.message)
      .with_label(Label::new((file, byte_range(d.span))).with_message(&d.message));
    for label in &d.labels {
      report =
        report.with_label(Label::new((file, byte_range(label.span))).with_message(&label.message));
    }
    for note in &d.notes {
      report = report.with_note(note);
    }
    report
      .finish()
      .write((file, Source::from(source)), &mut out)
      .expect("writing to a Vec cannot fail");
  }
  String::from_utf8(out).expect("ariadne emits valid UTF-8")
}
