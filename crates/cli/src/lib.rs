//! The `duckproof` command line.

mod settings;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

use clap::{Parser, Subcommand, ValueEnum};
use diagnostics::{
  HumanEmitConfig, JsonDiagnostic, LineIndex, SourceMap, emit_concise_string, emit_human_string,
  json_diagnostics,
};
use serde::Serialize;

#[derive(Parser)]
#[command(
  name = "duckproof",
  version,
  about = "A Python type checker with duck constraints"
)]
struct Cli {
  #[command(subcommand)]
  command: Command,
}

#[derive(Subcommand)]
enum Command {
  /// Type check Python files, or every `.py` file under a directory
  ///
  /// Diagnostics go to stdout and the summary to stderr. Exits with 0 when there are no errors,
  /// 1 when there are, and 2 when a file or the settings could not be read. Each lint is reported
  /// as `[tool.duckproof.rules]` says, in the nearest `pyproject.toml` at or above the paths that
  /// has settings for duckproof: "error", "warn" or "off".
  Check {
    #[arg(default_value = ".")]
    paths: Vec<PathBuf>,

    /// How to print diagnostics [default: full on a terminal, concise otherwise]
    #[arg(long, value_enum)]
    output_format: Option<OutputFormat>,

    /// The version of Python the code is to run on, such as `3.11`: an import of a module of
    /// the standard library that version does not have gets a warning (on Python 2, which
    /// typeshed's stubs do not cover, nothing is said) [default: the newest version typeshed's
    /// stubs know of]
    #[arg(long, value_parser = parse_python_version)]
    python_version: Option<tycheck::PythonVersion>,

    /// Explain what is not known: each `reveal_type` also says, for each object in what it
    /// shows that was given up on, where and why (handed to code that is not followed, changed
    /// by a call taken from its summary, by a loop that had not settled, ...), and through which
    /// calls. Slower; for finding out why something is `Unknown`
    #[arg(long)]
    why: bool,
  },
  /// Print the signature inferred for every function: what each parameter must provide
  ///
  /// Signatures go to stdout, one per line in source order:
  /// `path:line:column: def name(param: Constraint) -> Return`. An attribute marked `?` is read
  /// on only some paths. Parameters with no known requirement and unknown return types are
  /// printed bare. Exits with 0, or 2 when a file could not be read.
  Signatures {
    #[arg(default_value = ".")]
    paths: Vec<PathBuf>,

    #[arg(long, value_enum, default_value = "text")]
    output_format: SignatureFormat,
  },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SignatureFormat {
  /// One line per function: `path:line:column: def name(...)`
  Text,
  /// A single JSON document with every signature and a summary
  Json,
}

/// The document printed by `signatures --output-format json`.
#[derive(Serialize)]
struct JsonSignatureReport {
  signatures: Vec<JsonSignature>,
  summary: JsonSignatureSummary,
}

#[derive(Serialize)]
struct JsonSignature {
  file: String,
  line: usize,
  column: usize,
  name: String,
  /// The signature as the text format prints it.
  signature: String,
  params: Vec<JsonParam>,
  has_varargs: bool,
  has_kwargs: bool,
  /// `null` when unknown.
  returns: Option<String>,
  /// What the function is declared to return; `null` when it has no annotation.
  returns_annotation: Option<String>,
}

#[derive(Serialize)]
struct JsonParam {
  name: String,
  /// What the argument must provide; `null` when nothing is known to be required.
  constraint: Option<String>,
  /// What the parameter is declared to be; `null` when it has no annotation.
  annotation: Option<String>,
  has_default: bool,
  keyword_only: bool,
}

#[derive(Serialize)]
struct JsonSignatureSummary {
  files: usize,
  functions: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
  /// Source snippets with underlined spans, for reading in a terminal
  Full,
  /// One line per diagnostic: `path:line:column: severity[code]: message`
  Concise,
  /// A single JSON document with every diagnostic and a summary
  Json,
}

/// The document printed by `--output-format json`.
#[derive(Serialize)]
struct JsonReport {
  diagnostics: Vec<JsonDiagnostic>,
  summary: JsonSummary,
}

#[derive(Serialize)]
struct JsonSummary {
  files: usize,
  errors: usize,
  /// Findings a comment in the code asks not to be reported.
  ignored: usize,
}

pub fn run() -> ExitCode {
  match Cli::parse().command {
    Command::Check {
      paths,
      output_format,
      python_version,
      why,
    } => {
      tycheck::set_explaining(why);
      let format = output_format.unwrap_or(if io::stdout().is_terminal() {
        OutputFormat::Full
      } else {
        OutputFormat::Concise
      });
      check(
        &paths,
        format,
        python_version.unwrap_or_else(tycheck::newest_python),
      )
    }
    Command::Signatures {
      paths,
      output_format,
    } => signatures(&paths, output_format),
  }
}

const SKIPPED_DIRS: &[&str] = &["__pycache__", "node_modules", "venv"];

fn collect_python_files(path: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
  if !path.is_dir() {
    files.push(path.to_path_buf());
    return Ok(());
  }
  let mut entries: Vec<PathBuf> = fs::read_dir(path)?
    .map(|entry| entry.map(|entry| entry.path()))
    .collect::<io::Result<_>>()?;
  entries.sort();
  for entry in entries {
    let name = entry
      .file_name()
      .and_then(|name| name.to_str())
      .unwrap_or("");
    if entry.is_dir() {
      if !name.starts_with('.') && !SKIPPED_DIRS.contains(&name) {
        collect_python_files(&entry, files)?;
      }
    } else if entry.extension().is_some_and(|ext| ext == "py") {
      files.push(entry);
    }
  }
  Ok(())
}

/// Reads every Python file under `paths` as `(path to print, source)`, in a stable order.
/// On failure the error has been reported and the exit code is returned.
fn read_sources(paths: &[PathBuf]) -> Result<Vec<(String, String)>, ExitCode> {
  let mut files = Vec::new();
  for path in paths {
    if let Err(err) = collect_python_files(path, &mut files) {
      eprintln!("error: {}: {err}", path.display());
      return Err(ExitCode::from(2));
    }
  }
  // A file given twice (directly, and through its directory) is one file.
  let mut seen = std::collections::HashSet::new();
  files.retain(|file| seen.insert(fs::canonicalize(file).unwrap_or_else(|_| file.clone())));
  files
    .into_iter()
    .map(|file| match fs::read(&file) {
      Ok(bytes) => Ok((file.display().to_string(), decode(bytes))),
      Err(err) => {
        eprintln!("error: {}: {err}", file.display());
        Err(ExitCode::from(2))
      }
    })
    .collect()
}

/// The text of a source file. A file that is not UTF-8 is read as its coding declaration says
/// (`# -*- coding: latin-1 -*-`, common in Python 2 code) when that is Latin-1, and otherwise
/// with what is not UTF-8 replaced: what is checked is rarely inside a string or a comment,
/// where such bytes are.
fn decode(bytes: Vec<u8>) -> String {
  match String::from_utf8(bytes) {
    Ok(source) => source,
    Err(error) => {
      let bytes = error.into_bytes();
      if declares_latin1(&bytes) {
        bytes.iter().map(|&byte| char::from(byte)).collect()
      } else {
        String::from_utf8_lossy(&bytes).into_owned()
      }
    }
  }
}

/// Whether the coding declaration of `source`, on its first or second line (PEP 263), names
/// Latin-1.
fn declares_latin1(source: &[u8]) -> bool {
  source
    .split(|&byte| byte == b'\n')
    .take(2)
    .filter_map(|line| {
      let line = String::from_utf8_lossy(line).to_ascii_lowercase();
      let rest = line.trim_start().strip_prefix('#')?;
      let at = rest.find("coding")?;
      let name = rest[at + "coding".len()..].strip_prefix([':', '='])?;
      Some(
        name
          .trim_start()
          .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
          .next()
          .unwrap_or("")
          .replace('_', "-"),
      )
    })
    .any(|name| {
      matches!(
        name.as_str(),
        "latin-1" | "latin1" | "iso-8859-1" | "iso8859-1" | "l1"
      )
    })
}

/// Checks the files together, as one project, so imports between them are followed.
fn check_files(
  files: &[(String, String)],
  python: tycheck::PythonVersion,
) -> Vec<tycheck::CheckResult> {
  let files: Vec<tycheck::SourceFile<'_>> = files
    .iter()
    .map(|(path, source)| tycheck::SourceFile { path, source })
    .collect();
  tycheck::check_project_for(&files, python)
}

/// `3.11` as (3, 11).
fn parse_python_version(text: &str) -> Result<tycheck::PythonVersion, String> {
  let parsed = text
    .split_once('.')
    .and_then(|(major, minor)| Some((major.parse().ok()?, minor.parse().ok()?)));
  match parsed {
    Some((major @ (2 | 3), minor)) => Ok((major, minor)),
    _ => Err(format!(
      "`{text}` is not a version of Python, such as `3.11`"
    )),
  }
}

fn type_text(ty: &tycheck::Ty) -> Option<String> {
  (*ty != tycheck::Ty::External).then(|| ty.to_string())
}

fn signatures(paths: &[PathBuf], format: SignatureFormat) -> ExitCode {
  let files = match read_sources(paths) {
    Ok(files) => files,
    Err(code) => return code,
  };
  let results = check_files(&files, tycheck::newest_python());

  let mut json = Vec::new();
  let mut count = 0;
  for ((file, source), result) in files.iter().zip(&results) {
    let index = LineIndex::new(source);
    count += result.signatures.len();
    for signature in &result.signatures {
      let (line, column) = index.line_column(signature.span.start());
      match format {
        SignatureFormat::Text => println!("{file}:{line}:{column}: {signature}"),
        SignatureFormat::Json => json.push(JsonSignature {
          file: file.clone(),
          line,
          column,
          name: signature.name.clone(),
          signature: signature.to_string(),
          params: signature
            .params
            .iter()
            .map(|param| JsonParam {
              name: param.name.clone(),
              constraint: type_text(&param.constraint),
              annotation: param.annotation.clone(),
              has_default: param.has_default,
              keyword_only: param.keyword_only,
            })
            .collect(),
          has_varargs: signature.vararg.is_some(),
          has_kwargs: signature.kwarg.is_some(),
          returns: type_text(&signature.ret),
          returns_annotation: signature.returns.clone(),
        }),
      }
    }
  }

  if format == SignatureFormat::Json {
    let report = JsonSignatureReport {
      signatures: json,
      summary: JsonSignatureSummary {
        files: files.len(),
        functions: count,
      },
    };
    let rendered = serde_json::to_string_pretty(&report).expect("the report is serializable");
    println!("{rendered}");
  }

  eprintln!("Inferred {count} signature(s) in {} file(s)", files.len());
  ExitCode::SUCCESS
}

fn check(paths: &[PathBuf], format: OutputFormat, python: tycheck::PythonVersion) -> ExitCode {
  let settings = match settings::for_paths(paths) {
    Ok(settings) => settings,
    Err(problem) => {
      eprintln!("{problem}");
      return ExitCode::from(2);
    }
  };
  let files = match read_sources(paths) {
    Ok(files) => files,
    Err(code) => return code,
  };
  let mut results = check_files(&files, python);
  for result in &mut results {
    settings.levels.apply(&mut result.diagnostics);
  }

  let sources: SourceMap = files.iter().cloned().collect();
  let colors = io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
  let mut error_count = 0;
  let ignored: usize = results.iter().map(|result| result.ignored).sum();
  let mut json = Vec::new();
  for ((file, _), result) in files.iter().zip(&results) {
    error_count += result.diagnostics.errors().count();
    let file_label = file.clone();
    match format {
      OutputFormat::Full => {
        let cfg = HumanEmitConfig { colors, file_label };
        print!("{}", emit_human_string(&sources, &result.diagnostics, &cfg));
      }
      OutputFormat::Concise => {
        print!(
          "{}",
          emit_concise_string(&sources, &file_label, &result.diagnostics)
        );
      }
      OutputFormat::Json => {
        json.extend(json_diagnostics(&sources, &file_label, &result.diagnostics));
      }
    }
  }

  if format == OutputFormat::Json {
    let report = JsonReport {
      diagnostics: json,
      summary: JsonSummary {
        files: files.len(),
        errors: error_count,
        ignored,
      },
    };
    let rendered = serde_json::to_string_pretty(&report).expect("the report is serializable");
    println!("{rendered}");
  }

  let and_ignored = match ignored {
    0 => String::new(),
    count => format!(", ignored {count} finding(s)"),
  };
  eprintln!(
    "Checked {} file(s), found {error_count} error(s){and_ignored}",
    files.len()
  );
  if error_count == 0 {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn reads_latin1_by_its_coding_declaration() {
    let source = b"# -*- coding: latin-1 -*-\nNAME = \"caf\xe9\"\n".to_vec();
    assert_eq!(
      decode(source),
      "# -*- coding: latin-1 -*-\nNAME = \"caf\u{e9}\"\n"
    );
    let second_line =
      b"#!/usr/bin/env python\n# vim: set fileencoding=iso_8859_1 :\nX = \"\xe9\"\n";
    assert!(decode(second_line.to_vec()).ends_with("X = \"\u{e9}\"\n"));
  }

  #[test]
  fn replaces_what_is_not_utf8_otherwise() {
    assert_eq!(decode(b"X = \"\x93\"\n".to_vec()), "X = \"\u{fffd}\"\n");
    // A declaration past the second line does not count.
    let late = b"\n\n# coding: latin-1\nX = \"\xe9\"\n";
    assert!(decode(late.to_vec()).contains('\u{fffd}'));
  }
}
