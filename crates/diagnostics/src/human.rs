//! Human-readable (rustc-style) rendering of a [`DiagnosticBundle`].

use std::ops::Range;

use ariadne::{Cache, Config, IndexType, Label, Report, ReportKind, Source};

use crate::{DiagnosticBundle, Severity, SourceMap, TextRange};

pub struct HumanEmitConfig {
  pub colors: bool,
  /// Path of the file the diagnostics are for, as it is named in the source map.
  pub file_label: String,
}

/// The sources, by file and by which snippet of a finding is drawn: each is headed by a line of its
/// own, where one file named twice would be headed by the finding's.
struct Snippets<C>(C);

impl<C: Cache<String>> Cache<(String, usize)> for Snippets<C> {
  type Storage = C::Storage;

  fn fetch(&mut self, (file, _): &(String, usize)) -> Result<&Source<C::Storage>, impl std::fmt::Debug> {
    self.0.fetch(file)
  }

  fn display<'a>(&self, (file, _): &'a (String, usize)) -> Option<impl std::fmt::Display + 'a> {
    Some(file.clone())
  }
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
  let mut cache = Snippets(ariadne::sources(
    sources
      .iter()
      .map(|(path, source)| (path.clone(), source.as_str())),
  ));

  let mut out = Vec::new();
  for d in bundle.sorted() {
    let kind = match d.severity() {
      Severity::Error => ReportKind::Error,
      Severity::Warning => ReportKind::Warning,
      Severity::Information => ReportKind::Advice,
    };
    let mut report = Report::build(kind, ((file.clone(), 0), byte_range(d.span)))
      .with_config(config)
      .with_code(d.rule.code())
      .with_message(&d.message)
      .with_label(Label::new(((file.clone(), 0), byte_range(d.span))).with_message(&d.message));
    // The snippet a label goes in: the one before, where the label comes further on in its file.
    let mut snippet = (file.clone(), 0);
    let mut reached = d.span.start();
    for (order, label) in d.labels.iter().enumerate() {
      let label_file = label.file.clone().unwrap_or_else(|| file.clone());
      // A label into a file we have no source for cannot be drawn.
      if sources.contains_key(&label_file) {
        if snippet.0 != label_file || label.span.start() < reached {
          snippet = (label_file, order + 1);
        }
        reached = label.span.start();
        report = report.with_label(
          Label::new((snippet.clone(), byte_range(label.span)))
            .with_message(&label.message)
            .with_order(order as i32 + 1),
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
