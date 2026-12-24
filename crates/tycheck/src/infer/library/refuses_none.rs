//! Functions of the standard library that raise `TypeError` for `None`, whatever else they are given:
//! `refuses_none.txt`, one call a line, after the name the stubs give what it calls. What a stub
//! declares is no proof, as Python enforces no annotation; that each of these raises is, and the test
//! `none_is_refused_as_listed` has Python run every one.

use std::collections::HashMap;
use std::sync::OnceLock;

/// An argument that may not be `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::infer) enum Place {
  At(usize),
  Named(String),
}

/// The arguments of `function`, as the stubs name it, that may not be `None`.
pub(in crate::infer) fn refused_by(function: &str) -> &'static [Place] {
  static KNOWN: OnceLock<HashMap<&'static str, Vec<Place>>> = OnceLock::new();
  let known = KNOWN.get_or_init(|| {
    let mut known: HashMap<&str, Vec<Place>> = HashMap::new();
    for line in include_str!("refuses_none.txt").lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
      let (name, call) = line.split_once(' ').expect("a name and a call");
      known.entry(name).or_default().push(place_of_none(call));
    }
    known
  });
  known.get(function).map_or(&[], Vec::as_slice)
}

/// Which argument of `call` is `None`, among those of its last parentheses at the outer level.
fn place_of_none(call: &str) -> Place {
  let mut depth = 0;
  let mut starts = 0;
  for (at, c) in call.char_indices().rev() {
    match c {
      ')' => depth += 1,
      '(' => depth -= 1,
      _ => {}
    }
    if depth == 0 {
      starts = at + 1;
      break;
    }
  }
  let arguments = &call[starts..call.len() - 1];
  // No argument before it has a comma in it.
  let at = arguments.split(", ").position(|argument| argument == "None" || argument.ends_with("=None"));
  let at = at.expect("an argument that is `None`");
  match arguments.split(", ").nth(at).and_then(|argument| argument.split_once('=')) {
    Some((keyword, _)) => Place::Named(keyword.to_string()),
    None => Place::At(at),
  }
}
