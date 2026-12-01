//! The standard library's type stubs, from typeshed, built into the binary (see `build.rs`
//! and `typeshed/README.md`). A stub is read the first time a module is asked about.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

include!(concat!(env!("OUT_DIR"), "/stubs.rs"));

/// What a standard library module defines, star imports followed.
#[derive(Debug, Default)]
struct Defined {
  names: HashSet<String>,
  /// It does not list everything: it has a `__getattr__`, or a star import that could not be
  /// followed.
  incomplete: bool,
}

#[derive(Default)]
pub(crate) struct StdlibStubs {
  read: RefCell<HashMap<String, Option<Rc<Defined>>>>,
}

/// The stub of module `name`, if the standard library has one.
fn source(name: &str) -> Option<&'static str> {
  let path = name.replace('.', "/");
  [format!("{path}.pyi"), format!("{path}/__init__.pyi")]
    .iter()
    .find_map(|file| {
      STDLIB_STUBS
        .binary_search_by(|(stub, _)| (*stub).cmp(file.as_str()))
        .ok()
        .map(|index| STDLIB_STUBS[index].1)
    })
}

fn is_package(name: &str) -> bool {
  let file = format!("{}/__init__.pyi", name.replace('.', "/"));
  STDLIB_STUBS
    .binary_search_by(|(stub, _)| (*stub).cmp(file.as_str()))
    .is_ok()
}

impl StdlibStubs {
  /// Whether `name` is a module of the standard library.
  pub(crate) fn has_module(&self, name: &str) -> bool {
    source(name).is_some()
  }

  /// Whether the standard library module `module` certainly has nothing under `attr`, as far
  /// as its stub says: no name, and no submodule.
  pub(crate) fn lacks(&self, module: &str, attr: &str) -> bool {
    let dunder = attr.starts_with("__") && attr.ends_with("__");
    if dunder || self.has_module(&format!("{module}.{attr}")) {
      return false;
    }
    match self.defined(module, &mut Vec::new()) {
      Some(defined) => !defined.incomplete && !defined.names.contains(attr),
      None => false,
    }
  }

  fn defined(&self, module: &str, following: &mut Vec<String>) -> Option<Rc<Defined>> {
    if let Some(known) = self.read.borrow().get(module) {
      return known.clone();
    }
    let facts = hir::stub_facts(source(module)?);
    let mut defined = Defined {
      names: facts.names,
      incomplete: facts.incomplete,
    };
    following.push(module.to_string());
    for (level, from) in facts.star_imports {
      let Some(target) = resolve(module, level, from.as_deref()) else {
        defined.incomplete = true;
        continue;
      };
      if following.contains(&target) {
        continue;
      }
      match self.defined(&target, following) {
        Some(other) => {
          defined.incomplete |= other.incomplete;
          defined.names.extend(
            other
              .names
              .iter()
              .filter(|name| !name.starts_with('_'))
              .cloned(),
          );
        }
        None => defined.incomplete = true,
      }
    }
    following.pop();
    let defined = Rc::new(defined);
    self
      .read
      .borrow_mut()
      .insert(module.to_string(), Some(defined.clone()));
    Some(defined)
  }
}

/// The module `from <dots><from> import ...` in stub `module` refers to.
fn resolve(module: &str, level: u32, from: Option<&str>) -> Option<String> {
  if level == 0 {
    return from.map(str::to_string);
  }
  let mut package: Vec<&str> = module.split('.').collect();
  if !is_package(module) {
    package.pop();
  }
  for _ in 1..level {
    package.pop()?;
  }
  package.extend(from);
  Some(package.join(".")).filter(|name| !name.is_empty())
}
