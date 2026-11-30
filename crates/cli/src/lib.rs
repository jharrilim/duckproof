//! The `pycheck` command line.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

use clap::{Parser, Subcommand};
use diagnostics::{HumanEmitConfig, emit_human_string};

#[derive(Parser)]
#[command(
  name = "pycheck",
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
  Check {
    #[arg(default_value = ".")]
    paths: Vec<PathBuf>,
  },
}

pub fn run() -> ExitCode {
  match Cli::parse().command {
    Command::Check { paths } => check(&paths),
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

fn check(paths: &[PathBuf]) -> ExitCode {
  let mut files = Vec::new();
  for path in paths {
    if let Err(err) = collect_python_files(path, &mut files) {
      eprintln!("error: {}: {err}", path.display());
      return ExitCode::from(2);
    }
  }

  let colors = std::env::var_os("NO_COLOR").is_none();
  let mut error_count = 0;
  for file in &files {
    let source = match fs::read_to_string(file) {
      Ok(source) => source,
      Err(err) => {
        eprintln!("error: {}: {err}", file.display());
        return ExitCode::from(2);
      }
    };
    let result = tycheck::check_source(&source);
    error_count += result.diagnostics.errors().count();
    let cfg = HumanEmitConfig {
      colors,
      file_label: file.display().to_string(),
    };
    eprint!("{}", emit_human_string(&source, &result.diagnostics, &cfg));
  }

  eprintln!(
    "Checked {} file(s), found {error_count} error(s)",
    files.len()
  );
  if error_count == 0 {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  }
}
