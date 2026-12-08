//! The modules of a project: which file is which dotted module name, so imports between the
//! project's own files can be followed.

use std::collections::{HashMap, HashSet};

/// Maps the files being checked to module names, the way Python would import them.
#[derive(Debug, Default)]
pub struct ProjectIndex {
  /// Path of each module, as given.
  pub paths: Vec<String>,
  /// Dotted name of each module. A package's `__init__.py` has the package's name.
  names: Vec<String>,
  is_package_init: Vec<bool>,
  by_name: HashMap<String, usize>,
  /// Names that more than one file has (`a/util.py` and `b/util.py`). Which one an import
  /// means depends on where the importing program is run from, which is not known.
  ambiguous: HashSet<String>,
  /// Dotted names of the packages that contain modules, with or without an `__init__.py`.
  packages: HashSet<String>,
  /// What the directory of each package's `__init__.py` holds besides the files given, read
  /// once: see [`ProjectIndex::is_submodule`].
  listings: std::sync::Mutex<HashMap<usize, std::sync::Arc<Listing>>>,
}

/// What a package's directory holds that may be imported from it without being a file the
/// checker reads: directories, and compiled modules (`name.cpython-313-darwin.so`), by name.
#[derive(Debug, Default)]
struct Listing {
  names: HashSet<String>,
}

fn components(path: &str) -> Vec<&str> {
  path
    .split(['/', '\\'])
    .filter(|part| !part.is_empty() && *part != ".")
    .collect()
}

impl ProjectIndex {
  /// A file's module name is its path from the nearest ancestor directory that is not a
  /// package, a package being a directory with an `__init__.py` among the files given. So
  /// `src/app/models.py` is `app.models` if `src/app/__init__.py` exists and `src/__init__.py`
  /// does not.
  pub fn new(paths: &[&str]) -> Self {
    let split: Vec<Vec<&str>> = paths.iter().map(|path| components(path)).collect();
    let package_dirs: HashSet<Vec<&str>> = split
      .iter()
      .filter(|parts| parts.last() == Some(&"__init__.py"))
      .map(|parts| parts[..parts.len() - 1].to_vec())
      .collect();

    let mut index = ProjectIndex::default();
    for (id, parts) in split.iter().enumerate() {
      let (file, dirs) = parts.split_last().map_or(("", &[][..]), |(f, d)| (*f, d));
      let stem = file.strip_suffix(".py").unwrap_or(file);
      // The name starts above the outermost package the file is in. A directory without an
      // `__init__.py` inside a package is a namespace package (PEP 420), part of the name too.
      let start = (1..=dirs.len())
        .find(|end| package_dirs.contains(&dirs[..*end]))
        .map_or(dirs.len(), |end| end - 1);
      let mut name: Vec<&str> = dirs[start..].to_vec();
      let is_init = stem == "__init__";
      if !is_init {
        name.push(stem);
      }
      for end in 1..name.len() {
        index.packages.insert(name[..end].join("."));
      }
      let name = name.join(".");
      if is_init {
        index.packages.insert(name.clone());
      }
      if index.by_name.insert(name.clone(), id).is_some() {
        index.ambiguous.insert(name.clone());
      }
      index.paths.push(paths[id].to_string());
      index.names.push(name);
      index.is_package_init.push(is_init);
    }
    index
  }

  /// The dotted name of module `id`.
  pub fn name(&self, id: usize) -> &str {
    &self.names[id]
  }

  /// Whether module `id` is a package's `__init__.py`.
  pub fn is_package(&self, id: usize) -> bool {
    self.is_package_init[id]
  }

  pub fn len(&self) -> usize {
    self.paths.len()
  }

  pub fn is_empty(&self) -> bool {
    self.paths.is_empty()
  }

  /// The module with this dotted name, if it is one of the project's files.
  pub fn module(&self, name: &str) -> Option<usize> {
    if self.ambiguous.contains(name) {
      return None;
    }
    self.by_name.get(name).copied()
  }

  /// Whether `name` is a module or a package of the project.
  pub fn contains(&self, name: &str) -> bool {
    self.by_name.contains_key(name) || self.packages.contains(name)
  }

  /// Whether `source.name` is a module or package: one of the project's files, or, in a
  /// package of the project, one that is not a Python file the checker reads (a compiled
  /// extension, `name.cpython-313-darwin.so`; a directory of data, a namespace package).
  pub fn is_submodule(&self, source: &str, name: &str) -> bool {
    if self.contains(&format!("{source}.{name}")) {
      return true;
    }
    let Some(package) = self.module(source).filter(|id| self.is_package_init[*id]) else {
      return false;
    };
    self.listing(package).names.contains(name)
  }

  /// What the directory of package `package`'s `__init__.py` holds that may be imported, read
  /// the first time it is asked for. The checker asks again and again, while working out the
  /// order modules are imported in.
  fn listing(&self, package: usize) -> std::sync::Arc<Listing> {
    let mut listings = self.listings.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    listings
      .entry(package)
      .or_insert_with(|| {
        let mut listing = Listing::default();
        let dir = std::path::Path::new(&self.paths[package]).parent();
        let entries = dir.and_then(|dir| std::fs::read_dir(dir).ok());
        for entry in entries.into_iter().flatten().flatten() {
          let file = entry.file_name().to_string_lossy().into_owned();
          let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir())
            || (entry.file_type().is_ok_and(|kind| kind.is_symlink()) && entry.path().is_dir());
          if is_dir {
            listing.names.insert(file);
          } else if [".so", ".pyd", ".pyc"]
            .iter()
            .any(|extension| file.ends_with(extension))
            && let Some((name, _)) = file.split_once('.')
          {
            listing.names.insert(name.to_string());
          }
        }
        std::sync::Arc::new(listing)
      })
      .clone()
  }

  /// Whether the package module `id` is in has a module or package `name`: what Python 2's
  /// `import name` in it imports. A module outside any package has none.
  pub fn has_sibling(&self, id: usize, name: &str) -> bool {
    self
      .resolve(id, 1, Some(name))
      .is_some_and(|sibling| sibling.contains('.') && self.contains(&sibling))
  }

  /// The absolute module name that `from <dots><module> import ...` in `importer` refers to:
  /// `level` leading dots, each beyond the first going one package up.
  pub fn resolve(&self, importer: usize, level: u32, module: Option<&str>) -> Option<String> {
    if level == 0 {
      return module.map(str::to_string);
    }
    // The package the importing module is in; an `__init__.py` is its own package.
    let mut package: Vec<&str> = self.names[importer].split('.').collect();
    if !self.is_package_init[importer] {
      package.pop();
    }
    for _ in 1..level {
      package.pop()?;
    }
    package.retain(|part| !part.is_empty());
    package.extend(module);
    Some(package.join(".")).filter(|name| !name.is_empty())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn names_follow_packages() {
    let index = ProjectIndex::new(&[
      "src/app/__init__.py",
      "src/app/models.py",
      "src/app/api/__init__.py",
      "src/app/api/views.py",
      "src/manage.py",
      "./script.py",
    ]);
    assert_eq!(index.module("app"), Some(0));
    assert_eq!(index.module("app.models"), Some(1));
    assert_eq!(index.module("app.api.views"), Some(3));
    assert_eq!(index.module("manage"), Some(4));
    assert_eq!(index.module("script"), Some(5));
    assert!(index.contains("app.api"));
    assert!(!index.contains("src"));
  }

  #[test]
  fn relative_imports_resolve_against_the_package() {
    let index = ProjectIndex::new(&[
      "app/__init__.py",
      "app/models.py",
      "app/api/__init__.py",
      "app/api/views.py",
    ]);
    let views = index.module("app.api.views").unwrap();
    assert_eq!(
      index.resolve(views, 1, Some("forms")).as_deref(),
      Some("app.api.forms")
    );
    assert_eq!(
      index.resolve(views, 2, Some("models")).as_deref(),
      Some("app.models")
    );
    assert_eq!(index.resolve(views, 2, None).as_deref(), Some("app"));
    assert_eq!(
      index.resolve(views, 0, Some("os.path")).as_deref(),
      Some("os.path")
    );
    let init = index.module("app.api").unwrap();
    assert_eq!(
      index.resolve(init, 1, Some("views")).as_deref(),
      Some("app.api.views")
    );
  }

  #[test]
  fn siblings_are_in_the_same_package() {
    let index = ProjectIndex::new(&[
      "app/__init__.py",
      "app/models.py",
      "app/api/__init__.py",
      "app/api/views.py",
      "script.py",
    ]);
    let models = index.module("app.models").unwrap();
    assert!(index.has_sibling(models, "api"));
    assert!(index.has_sibling(models, "models"));
    assert!(!index.has_sibling(models, "views"));
    let views = index.module("app.api.views").unwrap();
    assert!(!index.has_sibling(views, "models"));
    let init = index.module("app.api").unwrap();
    assert!(index.has_sibling(init, "views"));
    // Outside any package there are none.
    assert!(!index.has_sibling(index.module("script").unwrap(), "app"));
  }
}
