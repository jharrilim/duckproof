//! Shared diagnostics for parsing, type checking, and tooling.
//!
//! Every phase reports into a [`DiagnosticBundle`]; emitters (full, concise and JSON)
//! render the bundle without knowing which phase produced it.

mod concise;
mod human;
mod ignores;
mod json;
mod levels;
mod position;
mod rules;

pub use concise::emit_concise_string;
pub use human::{HumanEmitConfig, emit_human_string};
pub use ignores::{Ignore, TypeIgnores};
pub use json::{JsonDiagnostic, JsonPosition, JsonRange, JsonRelated, json_diagnostics};
pub use levels::{Level, Levels, NotALint};
pub use position::LineIndex;
pub use rules::{Rule, RuleKind};
pub use ruff_text_size::{Ranged, TextRange, TextSize};

/// Source text of each file, by the path it is reported under.
pub type SourceMap = std::collections::HashMap<String, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
  Error,
  Warning,
  Information,
}

/// One diagnostic: the rule it is reported by, primary span, optional secondary labels and notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
  pub rule: Rule,
  /// Its rule's, unless the user gave that another (see [`Levels::apply`], which alone sets it).
  severity: Severity,
  pub message: String,
  pub span: TextRange,
  pub labels: Vec<SecondaryLabel>,
  pub notes: Vec<String>,
  /// It rests on type information Python does not enforce, an annotation or a typeshed stub, as
  /// what other type checkers report does: `# type: ignore` is for it too (see [`TypeIgnores`]).
  pub on_types: bool,
}

/// A secondary span with its own message (e.g. where a duck constraint was inferred).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecondaryLabel {
  /// The file `span` is in, when it is not the diagnostic's own.
  pub file: Option<String>,
  pub span: TextRange,
  pub message: String,
}

impl Severity {
  /// Lowercase name used by the concise and JSON formats.
  pub fn as_str(self) -> &'static str {
    match self {
      Severity::Error => "error",
      Severity::Warning => "warning",
      Severity::Information => "info",
    }
  }
}

impl Diagnostic {
  pub fn new(rule: Rule, message: impl Into<String>, span: TextRange) -> Self {
    Self {
      rule,
      severity: rule.severity(),
      message: message.into(),
      span,
      labels: Vec::new(),
      notes: Vec::new(),
      on_types: rule == Rule::Annotation,
    }
  }

  pub fn severity(&self) -> Severity {
    self.severity
  }

  /// The same finding where what it rests on is not proven, as `note` says.
  pub fn unproven(mut self, note: impl Into<String>) -> Self {
    self.rule = self.rule.unproven();
    self.severity = self.rule.severity();
    self.with_note(note)
  }

  /// [`Diagnostic::unproven`], where what it rests on is type information.
  pub fn unproven_by_types(self, note: impl Into<String>) -> Self {
    Self {
      on_types: true,
      ..self.unproven(note)
    }
  }

  /// [`Diagnostic::with_note`], where the note says what type information it rests on.
  pub fn with_types_note(self, note: impl Into<String>) -> Self {
    Self {
      on_types: true,
      ..self.with_note(note)
    }
  }

  pub fn with_label(self, span: TextRange, message: impl Into<String>) -> Self {
    self.with_label_in(None, span, message)
  }

  /// A label in `file`, or in the diagnostic's own file when `None`.
  pub fn with_label_in(
    mut self,
    file: Option<String>,
    span: TextRange,
    message: impl Into<String>,
  ) -> Self {
    self.labels.push(SecondaryLabel {
      file,
      span,
      message: message.into(),
    });
    self
  }

  pub fn with_note(mut self, note: impl Into<String>) -> Self {
    self.notes.push(note.into());
    self
  }

  pub fn is_error(&self) -> bool {
    self.severity == Severity::Error
  }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticBundle {
  pub items: Vec<Diagnostic>,
}

impl DiagnosticBundle {
  pub fn push(&mut self, diagnostic: Diagnostic) {
    self.items.push(diagnostic);
  }

  pub fn extend(&mut self, other: DiagnosticBundle) {
    self.items.extend(other.items);
  }

  pub fn is_empty(&self) -> bool {
    self.items.is_empty()
  }

  pub fn has_errors(&self) -> bool {
    self.items.iter().any(Diagnostic::is_error)
  }

  /// Diagnostics in source order, which is the order every emitter reports them in.
  pub fn sorted(&self) -> Vec<&Diagnostic> {
    let mut items: Vec<_> = self.items.iter().collect();
    items.sort_by_key(|d| (d.span.start(), d.span.end()));
    items
  }

  pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
    self.items.iter().filter(|d| d.is_error())
  }
}
