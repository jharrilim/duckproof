//! The standard library's type stubs, from typeshed, built into the binary (see `build.rs`
//! and `typeshed/README.md`). A stub is read the first time a module is asked about.

use std::cell::RefCell;
use crate::hash::{HashMap, HashSet};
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
  lowered: RefCell<HashMap<String, Option<&'static hir::Module>>>,
  /// Every function and class a value has been made for: what [`crate::ty::StubRef`] ids
  /// index.
  items: RefCell<Vec<Rc<StubItem>>>,
  item_ids: RefCell<HashMap<String, u32>>,
  /// See [`StdlibStubs::none_members`].
  none_members: RefCell<Option<Rc<HashSet<String>>>>,
  /// See [`StdlibStubs::parameter`], by the address of the annotation.
  parameters: RefCell<HashMap<usize, Rc<(hir::Annotation, bool)>>>,
  /// See [`StdlibStubs::lineage`], by the address of the class.
  lineages: RefCell<HashMap<usize, Rc<Lineage>>>,
  /// See [`StdlibStubs::meaning`], by module, name and depth.
  meanings: RefCell<HashMap<(String, String, u32), Option<Found>>>,
}

/// What the interpreters of every version of CPython really have, where typeshed's stubs do not say
/// so: written by `scripts/stdlib-names/update.py`, which says how each line reads.
static RECORDED: &str = include_str!("../recorded/stdlib.txt");

/// `RECORDED` read: for each module (`m json`) or class (`c inspect.Parameter`) some interpreter
/// has, the names found there besides the stub's, separated by spaces.
fn recorded() -> &'static HashMap<&'static str, &'static str> {
  static READ: std::sync::OnceLock<HashMap<&'static str, &'static str>> = std::sync::OnceLock::new();
  READ.get_or_init(|| {
    RECORDED
      .lines()
      .map(|line| {
        let end = line[2..].find(' ').map_or(line.len(), |at| at + 2);
        line.split_at(end)
      })
      .collect()
  })
}

/// Whether the interpreters asked have `what`, and none of them has `attr` in it.
fn never_has(what: &str, attr: &str) -> bool {
  // Nothing is recorded of a name that begins with an underscore. `*` is for one that answers to
  // names that cannot be listed.
  !attr.starts_with('_')
    && recorded()
      .get(what)
      .is_some_and(|names| !names.split(' ').any(|name| name == attr || name == "*"))
}

/// Whether `word` is in `text`, as a whole word, in a place `counts` says matters: given what comes
/// before it.
pub(crate) fn has_word(text: &str, word: &str, counts: impl Fn(&str) -> bool) -> bool {
  let within = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
  text.match_indices(word).any(|(at, _)| {
    let before = &text[..at];
    !within(before.chars().next_back()) && !within(text[at + word.len()..].chars().next()) && counts(before)
  })
}

/// Whether anything at all in the standard library may be called `name`: it is a word in some stub,
/// or was found in some version of CPython.
pub(crate) fn mentions(name: &str) -> bool {
  has_word(RECORDED, name, |_| true) || STDLIB_STUBS.iter().any(|(_, stub)| has_word(stub, name, |_| true))
}

/// Modules whose constants are those the system Python was built on has: an interpreter of another
/// may have more in capitals than was recorded.
const OF_THE_SYSTEM: &[&str] = &[
  "_socket", "_ssl", "errno", "fcntl", "mmap", "os", "posix", "resource", "select", "signal",
  "socket", "ssl", "stat", "syslog", "termios",
];

/// What other implementations of Python, and tools that package programs, put in `sys`.
const PUT_IN_SYS: &[&str] = &["frozen", "real_prefix", "pypy_version_info", "pypy_translation_info"];

/// A version of Python 3, as (3, minor).
pub type PythonVersion = (u32, u32);

/// Typeshed's list of the versions of Python each module of the standard library is in.
static VERSIONS: &str = include_str!("../typeshed/stdlib/VERSIONS");

/// `VERSIONS` read: for each module listed, the first version it is in and, if it has been
/// removed, the last.
fn versions() -> &'static HashMap<String, (PythonVersion, Option<PythonVersion>)> {
  static READ: std::sync::OnceLock<HashMap<String, (PythonVersion, Option<PythonVersion>)>> =
    std::sync::OnceLock::new();
  READ.get_or_init(|| {
    let version = |text: &str| -> Option<PythonVersion> {
      let (major, minor) = text.trim().split_once('.')?;
      Some((major.parse().ok()?, minor.parse().ok()?))
    };
    VERSIONS
      .lines()
      .filter_map(|line| {
        let line = line.split('#').next()?.trim();
        let (module, range) = line.split_once(':')?;
        let (first, last) = range.split_once('-')?;
        let last = match last.trim() {
          "" => None,
          last => Some(version(last)?),
        };
        Some((module.trim().to_string(), (version(first)?, last)))
      })
      .collect()
  })
}

/// The newest version of Python typeshed's stubs know of.
pub fn newest_python() -> PythonVersion {
  versions()
    .values()
    .flat_map(|(first, last)| std::iter::once(*first).chain(*last))
    .max()
    .unwrap_or((3, 0))
}

/// The versions of Python module `name` of the standard library is in: the first, and the
/// last if it has been removed. A submodule not listed has its package's.
pub(crate) fn module_versions(name: &str) -> Option<(PythonVersion, Option<PythonVersion>)> {
  let mut name = name;
  loop {
    if let Some(found) = versions().get(name) {
      return Some(*found);
    }
    name = name.rsplit_once('.')?.0;
  }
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

  /// Whether no version of CPython has anything under `attr` in module `module`, which its stub
  /// lacks (see [`StdlibStubs::lacks`]).
  pub(crate) fn module_never_has(&self, module: &str, attr: &str) -> bool {
    let of_the_system = OF_THE_SYSTEM.contains(&module) && !attr.contains(|c: char| c.is_lowercase());
    !of_the_system
      && !(module == "sys" && PUT_IN_SYS.contains(&attr))
      && never_has(&format!("m {module}"), attr)
  }

  /// Whether no version of CPython has anything under `attr` in an object of class `class`
  /// (`inspect.Parameter`), or the class itself, which its stub lacks.
  pub(crate) fn class_never_has(&self, class: &str, attr: &str) -> bool {
    never_has(&format!("c {class}"), attr)
  }

  /// Whether no object of the stub class the value `id` stands for has anything under `attr`: its
  /// stub says so, and no version of CPython has it.
  pub(crate) fn stub_class_never_has(&self, id: u32, attr: &str) -> bool {
    let StubItem::Class { name, source, class, .. } = &*self.get(id) else {
      return false;
    };
    // `object` gives what it gives under `__dunder__` names alone.
    if name == "builtins.object" {
      return !(attr.starts_with("__") && attr.ends_with("__"));
    }
    matches!(self.instance_member(source, class, attr), InstanceMember::Missing) && self.class_never_has(name, attr)
  }

  fn defined(&self, module: &str, following: &mut Vec<String>) -> Option<Rc<Defined>> {
    if let Some(known) = self.read.borrow().get(module) {
      return known.clone();
    }
    let facts = hir::stub_facts(source(module)?);
    let mut defined = Defined {
      names: facts.names.into_iter().collect(),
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

/// Whether `expr` is a name, or an attribute read from one, and so on (`context._default_context`).
fn names_read(module: &hir::Module, expr: hir::ExprId) -> bool {
  match &module.exprs[expr] {
    hir::Expr::Name(_) => true,
    hir::Expr::Attribute { object, .. } => names_read(module, *object),
    _ => false,
  }
}

/// What a stub declares a module variable to be.
#[derive(Clone, Copy, Debug)]
pub(crate) enum StubVariable {
  /// `name: T`, or `name: Final[T]`: of type `T`.
  Typed(&'static hir::Annotation),
  /// `name: Final = 20`: the value written out, a literal.
  Value(&'static hir::Expr),
  /// `shuffle = _inst.shuffle`: what reading an attribute of another of the stub module's names
  /// gives when the module runs (a method of an instance it keeps, bound to it), the expression
  /// in that module.
  Read(&'static hir::Module, &'static hir::Expr),
}

impl StubVariable {
  /// `name: annotation`, unless the annotation says nothing of the value: a type alias, a
  /// class variable, or `Final` without the type (and without a value).
  fn typed(annotation: &'static hir::Annotation) -> Option<StubVariable> {
    match annotation {
      hir::Annotation::Generic(final_, inner) if final_ == "Final" && inner.len() == 1 => {
        Some(StubVariable::Typed(&inner[0]))
      }
      hir::Annotation::Name(name) | hir::Annotation::Generic(name, _)
        if matches!(
          name.rsplit('.').next(),
          Some("TypeAlias" | "Final" | "ClassVar")
        ) =>
      {
        None
      }
      annotation => Some(StubVariable::Typed(annotation)),
    }
  }

  fn same_as(&self, other: &StubVariable) -> bool {
    match (self, other) {
      (StubVariable::Typed(mine), StubVariable::Typed(theirs)) => mine == theirs,
      (StubVariable::Value(mine), StubVariable::Value(theirs))
      | (StubVariable::Read(_, mine), StubVariable::Read(_, theirs)) => {
        format!("{mine:?}") == format!("{theirs:?}")
      }
      _ => false,
    }
  }
}

/// A function or class a stub defines, found by its module and name.
#[derive(Debug)]
pub(crate) enum StubItem {
  /// A function: each signature it may have, overloads and the definitions in branches for
  /// other versions or platforms. `skips_first` when its first parameter is given by how it
  /// is reached (a class method's `cls`).
  Function {
    name: String,
    /// The stub module it is defined in, where the names in its annotations are looked up.
    source: String,
    signatures: Vec<&'static hir::FunctionDef>,
    skips_first: bool,
    /// For a method read from an object of a stub class: that object (a
    /// [`crate::ty::Ty::StubInstance`]), which is what `Self` in the signature stands for.
    receiver: Option<crate::ty::Ty>,
    /// What the type variables of the class that defines it stand for, for that object.
    bindings: Vec<(String, crate::ty::Ty)>,
  },
  /// A class: calling it runs its `__new__` or `__init__`; its class methods are on it.
  Class {
    name: String,
    /// As for a function.
    source: String,
    module: &'static hir::Module,
    class: &'static hir::ClassDef,
  },
}

impl StdlibStubs {
  /// The value for `item`: the same one each time it is asked for.
  pub(crate) fn value(&self, item: StubItem) -> crate::ty::Ty {
    let name = item.name().to_string();
    // A method read through its class and through an object of it are two values.
    let key = match &item {
      StubItem::Function {
        skips_first: true,
        receiver,
        ..
      } => match receiver {
        Some(receiver) => format!("{name}#bound#{receiver:?}"),
        None => format!("{name}#bound"),
      },
      _ => name.clone(),
    };
    if let Some(id) = self.item_ids.borrow().get(&key) {
      return crate::ty::Ty::Stub(crate::ty::StubRef {
        id: *id,
        name: name.as_str().into(),
      });
    }
    let id = self.items.borrow().len() as u32;
    self.items.borrow_mut().push(Rc::new(item));
    self.item_ids.borrow_mut().insert(key, id);
    crate::ty::Ty::Stub(crate::ty::StubRef {
      id,
      name: name.as_str().into(),
    })
  }

  /// The function or class a value made by [`StdlibStubs::value`] stands for.
  pub(crate) fn get(&self, id: u32) -> Rc<StubItem> {
    self.items.borrow()[id as usize].clone()
  }
}

impl StubItem {
  pub(crate) fn name(&self) -> &str {
    match self {
      StubItem::Function { name, .. } | StubItem::Class { name, .. } => name,
    }
  }
}

/// The decorators a stub function may have and still be called as written.
fn plain_decorators(module: &hir::Module, def: &hir::FunctionDef) -> Option<(bool, bool)> {
  let (mut class_method, mut static_method) = (false, false);
  for call in &def.decorators {
    let hir::Expr::Call { callee, .. } = &module.exprs[*call] else {
      return None;
    };
    let name = match &module.exprs[*callee] {
      hir::Expr::Name(name) => name.as_str(),
      hir::Expr::Attribute { attr, .. } => attr.as_str(),
      // `@deprecated("...")`: the function as it is.
      hir::Expr::Call { .. } => "deprecated",
      _ => return None,
    };
    match name {
      "overload" | "final" | "abstractmethod" | "deprecated" | "type_check_only" => {}
      "classmethod" => class_method = true,
      "staticmethod" => static_method = true,
      _ => return None,
    }
  }
  Some((class_method, static_method))
}

/// Every statement of `body`, and of the branches in it, that is not in a function or class.
fn flat(body: &'static [hir::Stmt], found: &mut Vec<&'static hir::Stmt>) {
  for stmt in body {
    match stmt {
      hir::Stmt::If { body, orelse, .. } => {
        flat(body, found);
        flat(orelse, found);
      }
      stmt => found.push(stmt),
    }
  }
}

/// What `body` defines under `name`: its function definitions, or its class. `None` if the
/// name is bound some other way too, or not at all.
fn defined_in(
  body: &'static [hir::Stmt],
  name: &str,
) -> Option<Result<Vec<&'static hir::FunctionDef>, &'static hir::ClassDef>> {
  let mut stmts = Vec::new();
  flat(body, &mut stmts);
  let mut functions = Vec::new();
  let mut class = None;
  for stmt in stmts {
    match stmt {
      hir::Stmt::FunctionDef(def) if def.name == name => functions.push(def),
      hir::Stmt::ClassDef(def) if def.name == name => {
        class.get_or_insert(def);
      }
      hir::Stmt::Assign {
        target: hir::AssignTarget::Name(bound),
        ..
      }
      | hir::Stmt::Declare {
        target: hir::AssignTarget::Name(bound),
        ..
      } if bound == name => return None,
      _ => {}
    }
  }
  match (functions.is_empty(), class) {
    (false, None) => Some(Ok(functions)),
    (true, Some(class)) => Some(Err(class)),
    _ => None,
  }
}

impl StdlibStubs {
  /// The stub of module `name`, lowered. Kept for as long as the program runs.
  fn lowered(&self, name: &str) -> Option<&'static hir::Module> {
    if let Some(known) = self.lowered.borrow().get(name) {
      return *known;
    }
    let module = source(name).map(|source| &*Box::leak(Box::new(hir::lower_stub(source).0)));
    self.lowered.borrow_mut().insert(name.to_string(), module);
    module
  }

  /// The function or class module `module` defines as `name`, following what it imports
  /// from elsewhere under that name.
  pub(crate) fn item(&self, module: &str, name: &str) -> Option<StubItem> {
    self.item_in(module, name, 0)
  }

  /// Whether `from module import *` binds `name`, which does not begin with `_`.
  pub(crate) fn star_binds(&self, module: &str, name: &str) -> bool {
    self.item(module, name).is_some() || self.variable(module, name).is_some()
  }

  fn item_in(&self, module: &str, name: &str, depth: u32) -> Option<StubItem> {
    if depth > 4 || name.starts_with("__") {
      return None;
    }
    // Declared as variables that hold these classes.
    if module == "typing" && matches!(name, "Generic" | "Protocol") {
      return self.class_named(module, &format!("_{name}"));
    }
    let lowered = self.lowered(module)?;
    let qualified = format!("{module}.{name}");
    match defined_in(&lowered.body, name) {
      Some(Ok(signatures)) => {
        if signatures
          .iter()
          .any(|def| plain_decorators(lowered, def) != Some((false, false)))
        {
          return None;
        }
        return Some(StubItem::Function {
          name: qualified,
          source: module.to_string(),
          signatures,
          skips_first: false,
          receiver: None,
          bindings: Vec::new(),
        });
      }
      Some(Err(class)) => {
        return Some(StubItem::Class {
          name: qualified,
          source: module.to_string(),
          module: lowered,
          class,
        });
      }
      None => {}
    }
    let mut stmts = Vec::new();
    flat(&lowered.body, &mut stmts);
    // Bound once, to another name for it: `local = _thread._local`, or `Name = Other`.
    let bindings: Vec<hir::ExprId> = stmts
      .iter()
      .filter_map(|stmt| match stmt {
        hir::Stmt::Assign {
          target: hir::AssignTarget::Name(bound),
          value,
          augmented: false,
          ..
        } if bound == name => Some(*value),
        _ => None,
      })
      .collect();
    if let [value] = bindings.as_slice() {
      match &lowered.exprs[*value] {
        hir::Expr::Name(other) if other != name => {
          return self.item_in(module, other, depth + 1);
        }
        hir::Expr::Attribute { object, attr } => {
          if let hir::Expr::Name(imported) = &lowered.exprs[*object] {
            let target = stmts.iter().find_map(|stmt| match stmt {
              hir::Stmt::Import(aliases) => aliases.iter().find_map(|alias| {
                let bound = alias.asname.as_ref().unwrap_or(&alias.name);
                (bound == imported).then(|| alias.name.clone())
              }),
              _ => None,
            });
            if let Some(target) = target {
              return self.item_in(&target, attr, depth + 1);
            }
          }
        }
        _ => {}
      }
    }
    // Imported from another stub under the name.
    for stmt in stmts {
      let hir::Stmt::ImportFrom {
        level,
        module: from,
        names,
      } = stmt
      else {
        continue;
      };
      for alias in names {
        let bound = alias.asname.as_ref().unwrap_or(&alias.name);
        let target = resolve(module, *level, from.as_deref());
        if alias.name == "*" {
          if let Some(target) = target
            && let Some(found) = self.item_in(&target, name, depth + 1)
          {
            return Some(found);
          }
        } else if bound == name {
          return self.item_in(&target?, &alias.name, depth + 1);
        }
      }
    }
    None
  }

  /// What stub module `module` declares its variable `name` to be, following what it imports
  /// from elsewhere under the name: the stub module that declares it, where an annotation is to
  /// be read, and the declaration. `None` if the name is bound otherwise too, declared
  /// differently in different branches, or declared to be a type alias, a class variable, or a
  /// constant whose value is not a literal.
  pub(crate) fn variable(&self, module: &str, name: &str) -> Option<(String, StubVariable)> {
    self.variable_in(module, name, 0)
  }

  fn variable_in(&self, module: &str, name: &str, depth: u32) -> Option<(String, StubVariable)> {
    // What `typing` declares are forms for annotations (`Optional: _SpecialForm`), which
    // annotations read by their names.
    if depth > 4 || name.starts_with("__") || matches!(module, "typing" | "typing_extensions") {
      return None;
    }
    let lowered = self.lowered(module)?;
    let mut stmts = Vec::new();
    flat(&lowered.body, &mut stmts);
    let mut declared: Option<StubVariable> = None;
    let mut imported = None;
    for stmt in stmts {
      let found = match stmt {
        hir::Stmt::Declare {
          target: hir::AssignTarget::Name(bound),
          annotation,
        } if bound == name => StubVariable::typed(annotation),
        hir::Stmt::Assign {
          target: hir::AssignTarget::Name(bound),
          annotation: Some(annotation),
          value,
          ..
        } if bound == name => match annotation {
          // `INFO: Final = 20`
          hir::Annotation::Name(final_) if final_ == "Final" => match &lowered.exprs[*value] {
            literal @ (hir::Expr::Int(_) | hir::Expr::Str(_) | hir::Expr::Bool(_)) => {
              Some(StubVariable::Value(literal))
            }
            _ => None,
          },
          annotation => StubVariable::typed(annotation),
        },
        hir::Stmt::Assign {
          target: hir::AssignTarget::Name(bound),
          annotation: None,
          value,
          ..
        } if bound == name => match &lowered.exprs[*value] {
          read @ hir::Expr::Attribute { .. } if names_read(lowered, *value) => Some(StubVariable::Read(lowered, read)),
          _ => None,
        },
        hir::Stmt::Assign {
          target: hir::AssignTarget::Name(bound),
          ..
        } if bound == name => None,
        hir::Stmt::FunctionDef(def) if def.name == name => None,
        hir::Stmt::ClassDef(def) if def.name == name => None,
        hir::Stmt::ImportFrom {
          level,
          module: from,
          names,
        } => {
          for alias in names {
            let bound = alias.asname.as_ref().unwrap_or(&alias.name);
            let target = resolve(module, *level, from.as_deref());
            if alias.name == "*" {
              if imported.is_none()
                && let Some(target) = target
              {
                imported = self.variable_in(&target, name, depth + 1);
              }
            } else if bound == name {
              imported = self.variable_in(&target?, &alias.name, depth + 1);
            }
          }
          continue;
        }
        _ => continue,
      };
      // Bound some other way, or declared otherwise in another branch: not known.
      let found = found?;
      if declared.is_some_and(|other| !other.same_as(&found)) {
        return None;
      }
      declared = Some(found);
    }
    match (declared, imported) {
      (Some(declared), None) => Some((module.to_string(), declared)),
      (None, imported) => imported,
      (Some(_), Some(_)) => None,
    }
  }

  /// What reading `attr` from the stub class `class` gives, if it is a method called as
  /// written: a class method, a static method, or a method read through the class.
  pub(crate) fn class_member(
    &self,
    source: &str,
    module: &'static hir::Module,
    class_name: &str,
    class: &'static hir::ClassDef,
    attr: &str,
  ) -> Option<StubItem> {
    // Of the dunders, only `type.__new__`, a static method, which a metaclass of the project
    // may keep in a variable before calling it (`super_new = super(M, cls).__new__`), and the
    // attribute access every object has (data model 3.3.2), called through a class to go
    // around a subclass's own (`object.__setattr__(self, name, value)` in a frozen class): what
    // they take is what their stubs say, whatever class they are called for. Not `__init__`,
    // whose arguments `object` checks only where the class does not define `__new__`.
    let access = matches!(attr, "__setattr__" | "__delattr__" | "__getattribute__");
    if attr.starts_with("__") && !(class_name == "builtins.type" && attr == "__new__") && !access {
      return None;
    }
    let Some(Ok(signatures)) = defined_in(&class.body, attr) else {
      return None;
    };
    let kinds: Option<Vec<(bool, bool)>> = signatures
      .iter()
      .map(|def| plain_decorators(module, def))
      .collect();
    let kinds = kinds?;
    let class_method = kinds.iter().all(|(class_method, _)| *class_method);
    let plain = kinds.iter().all(|kind| *kind == (false, false));
    let static_method = kinds.iter().all(|(_, static_method)| *static_method);
    if !(class_method || plain || static_method) {
      return None;
    }
    Some(StubItem::Function {
      name: format!("{class_name}.{attr}"),
      source: source.to_string(),
      signatures,
      skips_first: class_method,
      receiver: None,
      bindings: Vec::new(),
    })
  }

  /// The signatures calling the stub class `class` is checked against: its own `__new__`, or
  /// else its own `__init__`. `None` if it has neither, and so inherits what it is called with.
  /// Not for one with a metaclass, whose `__call__` is what is run (`Enum("Color", ...)`).
  pub(crate) fn constructor(
    &self,
    module: &'static hir::Module,
    class: &'static hir::ClassDef,
  ) -> Option<Vec<&'static hir::FunctionDef>> {
    for name in ["__new__", "__init__"] {
      if let Some(Ok(signatures)) = defined_in(&class.body, name) {
        let plain = signatures
          .iter()
          .all(|def| plain_decorators(module, def).is_some());
        return plain.then_some(signatures);
      }
    }
    None
  }
}

/// Whether stub class `class`, or a class of the same stub it inherits from, has a metaclass.
fn has_metaclass(module: &'static hir::Module, class: &'static hir::ClassDef, depth: u32) -> bool {
  if class.has_unknown_bases {
    return true;
  }
  if depth > 8 {
    return false;
  }
  class.bases.iter().any(|base| match &module.exprs[*base] {
    hir::Expr::Name(name) => base_has_metaclass(module, name, depth),
    // `Generic[T]`, `Protocol[T]`.
    _ => false,
  })
}

/// Whether the class a stub names `name`, as a base, may have a metaclass: a builtin does not,
/// one the stub defines may, and one it binds some other way or imports is not known to not.
fn base_has_metaclass(module: &'static hir::Module, name: &str, depth: u32) -> bool {
  if hir::is_builtin(name) {
    return false;
  }
  let mut stmts = Vec::new();
  flat(&module.body, &mut stmts);
  let mut found = false;
  for stmt in stmts {
    match stmt {
      hir::Stmt::ClassDef(def) if def.name == name => {
        found = true;
        if has_metaclass(module, def, depth + 1) {
          return true;
        }
      }
      // `ReprEnum = Enum` on some versions.
      hir::Stmt::Assign {
        target: hir::AssignTarget::Name(bound),
        value,
        ..
      } if bound == name => {
        found = true;
        match &module.exprs[*value] {
          hir::Expr::Name(other) if other != name && depth < 8 => {
            if base_has_metaclass(module, other, depth + 1) {
              return true;
            }
          }
          _ => return true,
        }
      }
      _ => {}
    }
  }
  !found
}

/// What [`StdlibStubs::meaning`] finds: the module a name is defined in, and what it is there.
type Found = (String, Meaning);

/// What a name means in a stub, followed through imports.
#[derive(Clone)]
enum Meaning {
  /// A type alias: what it stands for, once for each branch that defines it.
  Alias(Vec<&'static hir::Annotation>),
  Class(&'static hir::ClassDef),
}

/// Whether base `base` of a stub class is `Protocol` or `Protocol[T]`.
fn is_protocol_base(module: &hir::Module, base: hir::ExprId) -> bool {
  let base = match &module.exprs[base] {
    hir::Expr::Subscript { object, .. } => *object,
    _ => base,
  };
  match &module.exprs[base] {
    hir::Expr::Name(name) => name == "Protocol",
    hir::Expr::Attribute { attr, .. } => attr == "Protocol",
    _ => false,
  }
}

/// The names a class body defines: its methods and the attributes it declares.
fn members(class: &'static hir::ClassDef) -> Vec<&'static str> {
  let mut stmts = Vec::new();
  flat(&class.body, &mut stmts);
  stmts
    .into_iter()
    .filter_map(|stmt| match stmt {
      hir::Stmt::FunctionDef(def) => Some(def.name.as_str()),
      hir::Stmt::Assign {
        target: hir::AssignTarget::Name(name),
        ..
      }
      | hir::Stmt::Declare {
        target: hir::AssignTarget::Name(name),
        ..
      } => Some(name.as_str()),
      _ => None,
    })
    .collect()
}

impl StdlibStubs {
  /// What `name` means in stub `module`: the module it is defined in, and what it is there.
  /// `None` when it is bound some other way (a `TypeVar`, a variable), or not found.
  /// Worked out once for each name.
  fn meaning(&self, module: &str, name: &str, depth: u32) -> Option<(String, Meaning)> {
    let key = (module.to_string(), name.to_string(), depth);
    if let Some(known) = self.meanings.borrow().get(&key) {
      return known.clone();
    }
    let found = self.find_meaning(module, name, depth);
    self.meanings.borrow_mut().insert(key, found.clone());
    found
  }

  fn find_meaning(&self, module: &str, name: &str, depth: u32) -> Option<(String, Meaning)> {
    if depth > 6 {
      return None;
    }
    let lowered = self.lowered(module)?;
    let aliases: Vec<&'static hir::Annotation> = lowered
      .type_aliases
      .iter()
      .filter(|(alias, _)| alias == name)
      .map(|(_, annotation)| annotation)
      .collect();
    if !aliases.is_empty() {
      return Some((module.to_string(), Meaning::Alias(aliases)));
    }
    let mut stmts = Vec::new();
    flat(&lowered.body, &mut stmts);
    let mut class = None;
    for stmt in &stmts {
      match stmt {
        // One for each of several versions: the newest is written first.
        hir::Stmt::ClassDef(def) if def.name == name => {
          class.get_or_insert(def);
        }
        hir::Stmt::FunctionDef(def) if def.name == name => return None,
        hir::Stmt::Assign {
          target: hir::AssignTarget::Name(bound),
          ..
        }
        | hir::Stmt::Declare {
          target: hir::AssignTarget::Name(bound),
          ..
        } if bound == name => return None,
        _ => {}
      }
    }
    if let Some(class) = class {
      return Some((module.to_string(), Meaning::Class(class)));
    }
    for stmt in &stmts {
      let hir::Stmt::ImportFrom {
        level,
        module: from,
        names,
      } = stmt
      else {
        continue;
      };
      for alias in names {
        let bound = alias.asname.as_ref().unwrap_or(&alias.name);
        let target = resolve(module, *level, from.as_deref());
        if alias.name == "*" {
          if let Some(target) = target
            && let Some(found) = self.meaning(&target, name, depth + 1)
          {
            return Some(found);
          }
        } else if bound == name {
          return self.meaning(&target?, &alias.name, depth + 1);
        }
      }
    }
    if module != "builtins" && hir::is_builtin(name) {
      return self.meaning("builtins", name, depth + 1);
    }
    None
  }

  /// What a stub function's parameter declares: `annotation`, written in stub `module`,
  /// with its aliases followed (see [`StdlibStubs::expand`]), and whether `None` certainly
  /// does not fit it (see [`StdlibStubs::rejects_none`]). Worked out once for each parameter.
  pub(crate) fn parameter(
    &self,
    module: &str,
    annotation: &'static hir::Annotation,
  ) -> Rc<(hir::Annotation, bool)> {
    let key = std::ptr::from_ref(annotation) as usize;
    if let Some(known) = self.parameters.borrow().get(&key) {
      return known.clone();
    }
    let found = Rc::new((
      self.expand(module, annotation),
      self.rejects_none(module, annotation),
    ));
    self.parameters.borrow_mut().insert(key, found.clone());
    found
  }

  /// `annotation`, written in stub `module`, with the type aliases in it replaced by what
  /// they stand for, so that it can be read without the stub.
  pub(crate) fn expand(&self, module: &str, annotation: &hir::Annotation) -> hir::Annotation {
    self.expand_at(module, annotation, 0)
  }

  fn expand_at(&self, module: &str, annotation: &hir::Annotation, depth: u32) -> hir::Annotation {
    use hir::Annotation;
    if depth > 8 {
      return Annotation::Unknown;
    }
    match annotation {
      Annotation::Name(name) => match self.meaning(module, name, 0) {
        Some((source, Meaning::Alias(aliases))) => {
          let first = self.expand_at(&source, aliases[0], depth + 1);
          let agree = aliases[1..]
            .iter()
            .all(|other| self.expand_at(&source, other, depth + 1) == first);
          if agree { first } else { Annotation::Unknown }
        }
        _ => annotation.clone(),
      },
      // `T | MaybeNone`: a `T`, but for `None` in cases too rare to be asked about each time, as
      // `sys.stdout` is where there is no console.
      Annotation::Union(members) => {
        let maybe_none = |member: &&Annotation| matches!(member, Annotation::Name(name) if name == "MaybeNone");
        let mut told = members.iter().filter(|member| !maybe_none(member)).peekable();
        match told.peek() {
          Some(only) if members.len() == 2 && maybe_none(&&members[1]) => self.expand_at(module, only, depth + 1),
          _ => Annotation::Union(told.map(|member| self.expand_at(module, member, depth + 1)).collect()),
        }
      }
      Annotation::Generic(name, arguments) => Annotation::Generic(
        name.clone(),
        arguments
          .iter()
          .map(|argument| self.expand_at(module, argument, depth + 1))
          .collect(),
      ),
      Annotation::List(items) => Annotation::List(
        items
          .iter()
          .map(|item| self.expand_at(module, item, depth + 1))
          .collect(),
      ),
      _ => annotation.clone(),
    }
  }

  /// Whether `None` certainly is not of the type `annotation`, written in stub `module`,
  /// declares: it is not `None`, `Optional`, `Any` or `object`, nor a protocol `None` has every
  /// member of, nor something this does not read (a `TypeVar`, say).
  fn rejects_none(&self, module: &str, annotation: &hir::Annotation) -> bool {
    self.rejects_none_at(module, annotation, 0)
  }

  fn rejects_none_at(&self, module: &str, annotation: &hir::Annotation, depth: u32) -> bool {
    use hir::Annotation;
    if depth > 8 {
      return false;
    }
    match annotation {
      Annotation::None => false,
      Annotation::Literal(values) => !values.contains(&hir::LiteralValue::None),
      Annotation::Union(members) => members
        .iter()
        .all(|member| self.rejects_none_at(module, member, depth + 1)),
      Annotation::Name(name) => self.name_rejects_none(module, name, depth),
      Annotation::Generic(name, arguments) => match name.as_str() {
        "Optional" => false,
        "Union" => arguments
          .iter()
          .all(|argument| self.rejects_none_at(module, argument, depth + 1)),
        "Annotated" => arguments
          .first()
          .is_some_and(|argument| self.rejects_none_at(module, argument, depth + 1)),
        _ => self.name_rejects_none(module, name, depth),
      },
      _ => false,
    }
  }

  fn name_rejects_none(&self, module: &str, name: &str, depth: u32) -> bool {
    match self.meaning(module, name, 0) {
      Some((source, Meaning::Alias(aliases))) => aliases
        .iter()
        .all(|alias| self.rejects_none_at(&source, alias, depth + 1)),
      Some((source, Meaning::Class(class))) => self.class_rejects_none(&source, class, depth),
      None => false,
    }
  }

  /// Whether `None` is certainly not an instance of stub class `class`, of `module`.
  fn class_rejects_none(&self, module: &str, class: &'static hir::ClassDef, depth: u32) -> bool {
    if matches!(class.name.as_str(), "object" | "NoneType" | "Any") {
      return false;
    }
    let Some(lowered) = self.lowered(module) else {
      return false;
    };
    let base_name = |base: &hir::ExprId| -> Option<&str> {
      let base = match &lowered.exprs[*base] {
        hir::Expr::Subscript { object, .. } => *object,
        _ => *base,
      };
      match &lowered.exprs[base] {
        hir::Expr::Name(name) => Some(name.as_str()),
        _ => None,
      }
    };
    // A class that inherits from `Any` may be anything.
    if class
      .bases
      .iter()
      .any(|base| base_name(base) == Some("Any"))
    {
      return false;
    }
    if !class
      .bases
      .iter()
      .any(|base| is_protocol_base(lowered, *base))
    {
      return true;
    }
    // A protocol: `None` is of it if it has every member it asks for, its own and those of
    // the protocols it extends.
    self.protocol_lacks_none_member(module, class, depth)
  }

  fn protocol_lacks_none_member(
    &self,
    module: &str,
    class: &'static hir::ClassDef,
    depth: u32,
  ) -> bool {
    if depth > 8 {
      return false;
    }
    let none_has = self.none_members();
    if members(class)
      .iter()
      .any(|member| !none_has.contains(*member))
    {
      return true;
    }
    let Some(lowered) = self.lowered(module) else {
      return false;
    };
    class.bases.iter().any(|base| {
      let base = match &lowered.exprs[*base] {
        hir::Expr::Subscript { object, .. } => *object,
        _ => *base,
      };
      let hir::Expr::Name(name) = &lowered.exprs[base] else {
        return false;
      };
      match self.meaning(module, name, 0) {
        Some((source, Meaning::Class(base))) => {
          let Some(base_module) = self.lowered(&source) else {
            return false;
          };
          base
            .bases
            .iter()
            .any(|base| is_protocol_base(base_module, *base))
            && self.protocol_lacks_none_member(&source, base, depth + 1)
        }
        _ => false,
      }
    })
  }

  /// The members `None` has: those of `object`, and `__bool__`.
  fn none_members(&self) -> Rc<HashSet<String>> {
    if let Some(known) = &*self.none_members.borrow() {
      return known.clone();
    }
    let mut found: HashSet<String> = HashSet::from_iter(["__bool__".to_string()]);
    if let Some((_, Meaning::Class(object))) = self.meaning("builtins", "object", 0) {
      found.extend(members(object).into_iter().map(str::to_string));
    }
    let found = Rc::new(found);
    *self.none_members.borrow_mut() = Some(found.clone());
    found
  }
}

/// What an object of a stub class has under a name.
pub(crate) enum InstanceMember {
  /// Nothing: neither the class nor any class it inherits from has it, and all of them are
  /// known.
  Missing,
  /// Something this does not say more of: a value assigned in the class body, a nested
  /// class, a method with decorators not read, or a name not found in a class that may have
  /// more than its stub lists.
  Unknown,
  /// A method, called with the object first: what reading it gives is this function.
  Method(StubItem),
  /// A declared attribute, or a property: of the type this annotation, written in the stub
  /// module `source`, declares.
  Declared {
    source: String,
    annotation: &'static hir::Annotation,
  },
}

/// The classes a stub class is made of, itself first and `object` last.
pub(crate) struct Lineage {
  pub(crate) classes: Vec<LineageClass>,
  /// An object may have more than these classes list: a base is not known (`Any`, a
  /// metaclass, a name the stubs do not define as a class), one is a protocol or other
  /// abstract type that real objects are subclasses of, or one answers any name
  /// (`__getattr__`).
  open: bool,
}

/// One class of a [`Lineage`].
pub(crate) struct LineageClass {
  /// The stub module that defines it.
  pub(crate) source: String,
  pub(crate) class: &'static hir::ClassDef,
  /// Its type variables, in order: what `Mapping[str, int]` gives a value for.
  pub(crate) params: Vec<String>,
  /// How it was reached: the class of the lineage it is a base of, and what that one's base
  /// gives each of its type variables, written in that one's module. `None` for the first
  /// class, and for `object`, which has none.
  pub(crate) via: Option<(usize, Vec<hir::Annotation>)>,
}

impl StdlibStubs {
  /// The class `name` means in stub module `module`, as a value: `None` if it is not a class.
  /// A dotted name is of the module the stub imports: `types.MappingProxyType`.
  pub(crate) fn class_named(&self, module: &str, name: &str) -> Option<StubItem> {
    let found = match name.rsplit_once('.') {
      Some((from, attr)) => self.meaning(from, attr, 0),
      None => self.meaning(module, name, 0),
    };
    let (source, Meaning::Class(class)) = found? else {
      return None;
    };
    let lowered = self.lowered(&source)?;
    Some(StubItem::Class {
      name: format!("{source}.{}", class.name),
      source,
      module: lowered,
      class,
    })
  }

  /// Whether calling the stub class the value `id` stands for makes an object of it: it has no
  /// metaclass whose `__call__` may make anything (`Enum("Color", "RED")` makes a class). One that
  /// leaves that to `type` (`ABCMeta`, of the classes of `io`) makes objects as `type` does (3.3.3.7).
  pub(crate) fn makes_instances_of(&self, id: u32) -> bool {
    match &*self.get(id) {
      // What its own stub says is enough for most; a base it imports is followed there.
      StubItem::Class { module, class, .. } => {
        !has_metaclass(module, class, 0)
          || match self.metaclass_of(id) {
            Some(Some(crate::ty::Ty::Stub(metaclass))) => self.calls_as_type(metaclass.id),
            metaclass => metaclass == Some(None),
          }
      }
      StubItem::Function { .. } => false,
    }
  }

  /// Whether metaclass `id` leaves calling a class to `type`: neither it nor what it inherits from
  /// besides `type` defines `__call__`.
  fn calls_as_type(&self, id: u32) -> bool {
    let StubItem::Class { source, class, .. } = &*self.get(id) else {
      return false;
    };
    let lineage = self.lineage(source, class);
    let own = lineage.classes.iter().filter(|known| known.source != "builtins");
    own.into_iter().all(|known| !members(known.class).contains(&"__call__"))
  }

  /// The metaclass of the stub class the value `id` stands for, as Python picks it (3.3.3.3):
  /// the most derived of those it and the classes it inherits from name with `metaclass=`,
  /// `Some(None)` for `type`, where none does. `None` where that is not known: a base the
  /// stubs do not define as a class, `Any`, a protocol or `TypedDict` (made by metaclasses of
  /// `typing`'s own), or metaclasses neither of which derives from the other.
  pub(crate) fn metaclass_of(&self, id: u32) -> Option<Option<crate::ty::Ty>> {
    let StubItem::Class { name, source, class, .. } = &*self.get(id) else {
      return None;
    };
    // Which its stub does not say of it.
    if name == "typing._Protocol" {
      let metaclass = self.class_named("typing", "_ProtocolMeta")?;
      return Some(Some(self.value(metaclass)));
    }
    let lineage = self.lineage(source, class);
    let mut named: Vec<StubItem> = Vec::new();
    for known in &lineage.classes {
      let module = self.lowered(&known.source)?;
      for base in &known.class.bases {
        let base = match &module.exprs[*base] {
          hir::Expr::Subscript { object, .. } => *object,
          _ => *base,
        };
        match dotted(module, base).as_deref() {
          Some("Protocol" | "TypedDict" | "Any") => return None,
          Some("Generic" | "NamedTuple") => {}
          Some(name) => {
            let (from, name) = match name.rsplit_once('.') {
              Some((from, name)) => (from.to_string(), name),
              None => (known.source.clone(), name),
            };
            if !matches!(self.meaning(&from, name, 0), Some((_, Meaning::Class(_)))) {
              return None;
            }
          }
          None => return None,
        }
      }
      if known.class.has_unknown_bases {
        // `metaclass=M`, and nothing else besides the bases.
        if !known.class.metaclass_only || known.class.keywords.is_empty() {
          return None;
        }
        for keyword in &known.class.keywords {
          let name = dotted(module, *keyword)?;
          named.push(self.class_named(&known.source, &name)?);
        }
      }
    }
    let values: Vec<crate::ty::Ty> = named.into_iter().map(|item| self.value(item)).collect();
    let id_of = |value: &crate::ty::Ty| match value {
      crate::ty::Ty::Stub(stub) => stub.id,
      _ => unreachable!("a stub item's value is a stub"),
    };
    let Some(first) = values.first() else {
      return Some(None);
    };
    let winner = values
      .iter()
      .find(|candidate| {
        values
          .iter()
          .all(|other| self.inherits(id_of(candidate), id_of(other)))
      })
      .unwrap_or(first);
    if !values
      .iter()
      .all(|other| self.inherits(id_of(winner), id_of(other)))
    {
      return None;
    }
    Some(Some(winner.clone()))
  }

  /// Whether the stub class the value `id` stands for, or one it inherits from, defines `name`;
  /// `None` where what it inherits from is not all known.
  pub(crate) fn class_defines(&self, id: u32, name: &str) -> Option<bool> {
    let StubItem::Class { source, class, .. } = &*self.get(id) else {
      return None;
    };
    let lineage = self.lineage(source, class);
    let defines = lineage.classes.iter().any(|known| members(known.class).contains(&name));
    // Its metaclass is known only where every class it inherits from is found.
    (defines || self.metaclass_of(id).is_some()).then_some(defines)
  }

  /// [`StdlibStubs::class_defines`], not counting what every class has from `object`; `None` also
  /// where it may have more than its stub says.
  pub(crate) fn class_defines_itself(&self, id: u32, name: &str) -> Option<bool> {
    let StubItem::Class { source, class, .. } = &*self.get(id) else {
      return None;
    };
    let lineage = self.lineage(source, class);
    let own = lineage.classes.iter().filter(|known| known.source != "builtins" || known.class.name != "object");
    let defines = own.into_iter().any(|known| members(known.class).contains(&name));
    (defines || !lineage.open).then_some(defines)
  }

  /// Whether stub class `sub` (the value `id` stands for) is stub class `base` or inherits
  /// from it.
  pub(crate) fn inherits(&self, sub: u32, base: u32) -> bool {
    let (StubItem::Class { source, class, .. }, StubItem::Class { class: wanted, .. }) =
      (&*self.get(sub), &*self.get(base))
    else {
      return false;
    };
    self
      .lineage(source, class)
      .classes
      .iter()
      .any(|known| std::ptr::eq(known.class, *wanted))
  }

  /// Whether stub class `abstract` declares a method abstract, itself or through what it
  /// inherits, that stub class `own` has nowhere among what it is and inherits: an object
  /// of `own` cannot then be an instance of `abstract` by what it defines, as the abstract
  /// classes of `collections.abc` decide (`Iterator` asks for `__next__`).
  pub(crate) fn lacks_abstract_of(&self, own: u32, abstract_class: u32) -> bool {
    let (
      StubItem::Class {
        source: own_source,
        class: own_class,
        ..
      },
      StubItem::Class { source, class, .. },
    ) = (&*self.get(own), &*self.get(abstract_class))
    else {
      return false;
    };
    let mut required = Vec::new();
    for known in &self.lineage(source, class).classes {
      let Some(module) = self.lowered(&known.source) else {
        return false;
      };
      let mut stmts = Vec::new();
      flat(&known.class.body, &mut stmts);
      for stmt in stmts {
        let hir::Stmt::FunctionDef(def) = stmt else {
          continue;
        };
        let declared_abstract = def.decorators.iter().any(|call| {
          let hir::Expr::Call { callee, .. } = &module.exprs[*call] else {
            return false;
          };
          match &module.exprs[*callee] {
            hir::Expr::Name(name) => name == "abstractmethod",
            hir::Expr::Attribute { attr, .. } => attr == "abstractmethod",
            _ => false,
          }
        });
        if declared_abstract {
          required.push(def.name.clone());
        }
      }
    }
    let has = self.lineage(own_source, own_class);
    required.iter().any(|name| {
      !has
        .classes
        .iter()
        .any(|known| defined_in(&known.class.body, name).is_some())
    })
  }

  /// Whether the stub module that defines stub class `id` defines a class that inherits from
  /// it: `ast.AST`, `xml.dom.minidom.Node`. An object a stub declares to be of it is then often
  /// of one of those, which has more.
  pub(crate) fn subclassed(&self, id: u32) -> bool {
    let StubItem::Class { module, class, .. } = &*self.get(id) else {
      return false;
    };
    let mut stmts = Vec::new();
    flat(&module.body, &mut stmts);
    stmts.iter().any(|stmt| {
      let hir::Stmt::ClassDef(other) = stmt else {
        return false;
      };
      other.bases.iter().any(|base| {
        let base = match &module.exprs[*base] {
          hir::Expr::Subscript { object, .. } => *object,
          _ => *base,
        };
        matches!(&module.exprs[base], hir::Expr::Name(name) if *name == class.name)
      })
    })
  }

  /// The classes stub class `class`, of module `source`, is made of.
  pub(crate) fn lineage(&self, source: &str, class: &'static hir::ClassDef) -> Rc<Lineage> {
    let key = std::ptr::from_ref(class) as usize;
    if let Some(known) = self.lineages.borrow().get(&key) {
      return known.clone();
    }
    let mut lineage = Lineage {
      classes: Vec::new(),
      open: false,
    };
    self.gather(source, class, &mut lineage, 0, None);
    if let Some((source, Meaning::Class(object))) = self.meaning("builtins", "object", 0)
      && !lineage
        .classes
        .iter()
        .any(|known| std::ptr::eq(known.class, object))
    {
      lineage.classes.push(LineageClass {
        source,
        class: object,
        params: Vec::new(),
        via: None,
      });
    }
    // Answering any name: `object`'s own `__getattribute__` is the usual lookup.
    lineage.open |= lineage.classes.iter().any(|known| {
      let (module, class) = (&known.source, known.class);
      let hooks: &[&str] = if module == "builtins" && class.name == "object" {
        &["__getattr__"]
      } else {
        &["__getattr__", "__getattribute__"]
      };
      members(class).iter().any(|member| hooks.contains(member))
    });
    let lineage = Rc::new(lineage);
    self.lineages.borrow_mut().insert(key, lineage.clone());
    lineage
  }

  fn gather(
    &self,
    source: &str,
    class: &'static hir::ClassDef,
    lineage: &mut Lineage,
    depth: u32,
    via: Option<(usize, Vec<hir::Annotation>)>,
  ) {
    if depth > 12
      || lineage
        .classes
        .iter()
        .any(|known| std::ptr::eq(known.class, class))
    {
      return;
    }
    let module = self.lowered(source);
    let here = lineage.classes.len();
    lineage.classes.push(LineageClass {
      source: source.to_string(),
      class,
      params: module.map_or_else(Vec::new, |module| self.type_params(source, module, class)),
      via,
    });
    // A metaclass of the class itself may make anything, and `ABCMeta` makes it abstract;
    // one further up (`ABC` under `PathLike`) gives its objects nothing.
    if depth == 0 && class.has_unknown_bases {
      lineage.open = true;
    }
    let Some(module) = module else {
      lineage.open = true;
      return;
    };
    // An abstract class: real objects are of classes that inherit from it.
    if depth == 0
      && (matches!(
        source,
        "typing"
          | "typing_extensions"
          | "collections.abc"
          | "_collections_abc"
          | "abc"
          | "_typeshed"
          | "numbers"
      ) || is_abstract(module, class))
    {
      lineage.open = true;
    }
    for base in &class.bases {
      let (base, arguments) = match &module.exprs[*base] {
        hir::Expr::Subscript { object, index } => (*object, type_arguments(module, *index)),
        _ => (*base, Vec::new()),
      };
      let via = || Some((here, arguments.clone()));
      let name = match &module.exprs[base] {
        hir::Expr::Name(name) => name.as_str(),
        // `xml.dom.Node`: a class of the module the stub imports.
        hir::Expr::Attribute { object, attr } => {
          match dotted(module, *object).and_then(|from| self.meaning(&from, attr, 0)) {
            Some((base_source, Meaning::Class(base_class))) => {
              self.gather(&base_source, base_class, lineage, depth + 1, via());
            }
            _ => lineage.open = true,
          }
          continue;
        }
        _ => {
          lineage.open = true;
          continue;
        }
      };
      match name {
        "Generic" => {}
        // A protocol: what real objects are made of is a class that has it as a base. Not so
        // for a class that inherits from one (`dict` from `MutableMapping`).
        "Protocol" | "NamedTuple" | "TypedDict" if depth == 0 => lineage.open = true,
        "Protocol" | "NamedTuple" | "TypedDict" => {}
        "Any" => lineage.open = true,
        _ => match self.meaning(source, name, 0) {
          Some((base_source, Meaning::Class(base_class))) => {
            self.gather(&base_source, base_class, lineage, depth + 1, via());
          }
          _ => lineage.open = true,
        },
      }
    }
  }

  /// What an object of stub class `class`, of module `source`, has under `attr`.
  pub(crate) fn instance_member(
    &self,
    source: &str,
    class: &'static hir::ClassDef,
    attr: &str,
  ) -> InstanceMember {
    self.instance_member_at(source, class, attr).0
  }

  /// [`StdlibStubs::instance_member`], and which class of the class's [`Lineage`] has it.
  pub(crate) fn instance_member_at(
    &self,
    source: &str,
    class: &'static hir::ClassDef,
    attr: &str,
  ) -> (InstanceMember, usize) {
    let lineage = self.lineage(source, class);
    for (index, known) in lineage.classes.iter().enumerate() {
      let Some(module) = self.lowered(&known.source) else {
        return (InstanceMember::Unknown, index);
      };
      if let Some(found) = self.own_member(&known.source, module, known.class, attr) {
        return (found, index);
      }
    }
    if lineage.open {
      (InstanceMember::Unknown, 0)
    } else {
      (InstanceMember::Missing, 0)
    }
  }

  /// The type variables of stub class `class`, of module `source`, in order: those
  /// `Generic[...]` or `Protocol[...]` lists, or else each one its bases name, as first named.
  fn type_params(
    &self,
    source: &str,
    module: &'static hir::Module,
    class: &'static hir::ClassDef,
  ) -> Vec<String> {
    let mut named = Vec::new();
    for base in &class.bases {
      let hir::Expr::Subscript { object, index } = &module.exprs[*base] else {
        continue;
      };
      let arguments = type_arguments(module, *index);
      let listed = match &module.exprs[*object] {
        hir::Expr::Name(name) | hir::Expr::Attribute { attr: name, .. } => {
          name == "Generic" || name == "Protocol"
        }
        _ => false,
      };
      if listed {
        return arguments
          .iter()
          .map(|argument| match argument {
            hir::Annotation::Name(name) => name.clone(),
            // Not one this reads: it still has its place.
            _ => String::new(),
          })
          .collect();
      }
      for argument in &arguments {
        self.type_vars_in(source, argument, &mut named);
      }
    }
    named
  }

  /// Adds the type variables `annotation`, written in stub `source`, names to `found`, in
  /// order, each once.
  fn type_vars_in(&self, source: &str, annotation: &hir::Annotation, found: &mut Vec<String>) {
    match annotation {
      hir::Annotation::Name(name) => {
        if !found.contains(name) && self.is_type_var(source, name, 0) {
          found.push(name.clone());
        }
      }
      hir::Annotation::Generic(_, arguments)
      | hir::Annotation::Union(arguments)
      | hir::Annotation::List(arguments) => {
        for argument in arguments {
          self.type_vars_in(source, argument, found);
        }
      }
      _ => {}
    }
  }

  /// Whether `name` is a type variable in stub `module`: bound to `TypeVar(...)` (or a
  /// `ParamSpec` or `TypeVarTuple`, which take a place among them too) there, or imported
  /// from where it is.
  pub(crate) fn is_type_var(&self, module: &str, name: &str, depth: u32) -> bool {
    if depth > 4 {
      return false;
    }
    let Some(lowered) = self.lowered(module) else {
      return false;
    };
    let mut stmts = Vec::new();
    flat(&lowered.body, &mut stmts);
    stmts.iter().any(|stmt| match stmt {
      hir::Stmt::Assign {
        target: hir::AssignTarget::Name(bound),
        value,
        ..
      } if bound == name => {
        let hir::Expr::Call { callee, .. } = &lowered.exprs[*value] else {
          return false;
        };
        matches!(&lowered.exprs[*callee],
          hir::Expr::Name(called) | hir::Expr::Attribute { attr: called, .. }
            if matches!(called.as_str(), "TypeVar" | "ParamSpec" | "TypeVarTuple"))
      }
      hir::Stmt::ImportFrom {
        level,
        module: from,
        names,
      } => names.iter().any(|alias| {
        alias.asname.as_ref().unwrap_or(&alias.name) == name
          && resolve(module, *level, from.as_deref())
            .is_some_and(|target| self.is_type_var(&target, &alias.name, depth + 1))
      }),
      _ => false,
    })
  }

  /// What class `owner` itself has under `attr`, for an object of it.
  fn own_member(
    &self,
    source: &str,
    module: &'static hir::Module,
    owner: &'static hir::ClassDef,
    attr: &str,
  ) -> Option<InstanceMember> {
    let mut stmts = Vec::new();
    flat(&owner.body, &mut stmts);
    let mut functions = Vec::new();
    let mut found = false;
    for stmt in stmts {
      match stmt {
        hir::Stmt::FunctionDef(def) if def.name == attr => {
          found = true;
          functions.push(def);
        }
        hir::Stmt::Declare {
          target: hir::AssignTarget::Name(bound),
          annotation,
          ..
        } if bound == attr => {
          return Some(InstanceMember::Declared {
            source: source.to_string(),
            annotation,
          });
        }
        hir::Stmt::Assign {
          target: hir::AssignTarget::Name(bound),
          ..
        } if bound == attr => return Some(InstanceMember::Unknown),
        hir::Stmt::ClassDef(def) if def.name == attr => return Some(InstanceMember::Unknown),
        _ => {}
      }
    }
    if !found {
      return None;
    }
    // A property: what its getter declares it returns.
    let is_property = |def: &hir::FunctionDef| {
      def.decorators.iter().any(|call| {
        let hir::Expr::Call { callee, .. } = &module.exprs[*call] else {
          return false;
        };
        matches!(&module.exprs[*callee],
          hir::Expr::Name(name) if name == "property" || name == "cached_property")
      })
    };
    if let Some(getter) = functions.iter().find(|def| is_property(def)) {
      return Some(match &getter.returns {
        Some(annotation) => InstanceMember::Declared {
          source: source.to_string(),
          annotation,
        },
        None => InstanceMember::Unknown,
      });
    }
    let kinds: Option<Vec<(bool, bool)>> = functions
      .iter()
      .map(|def| plain_decorators(module, def))
      .collect();
    let Some(kinds) = kinds else {
      return Some(InstanceMember::Unknown);
    };
    let static_method = kinds.iter().all(|(_, static_method)| *static_method);
    let bound = kinds.iter().all(|(_, static_method)| !*static_method);
    if !(static_method || bound) {
      return Some(InstanceMember::Unknown);
    }
    Some(InstanceMember::Method(StubItem::Function {
      name: format!("{source}.{}.{attr}", owner.name),
      source: source.to_string(),
      signatures: functions,
      skips_first: bound,
      receiver: None,
      bindings: Vec::new(),
    }))
  }
}

/// The type arguments subscript index `index` of a stub's base class gives, as annotations:
/// `str, int` of `Mapping[str, int]`.
fn type_arguments(module: &hir::Module, index: hir::ExprId) -> Vec<hir::Annotation> {
  match &module.exprs[index] {
    hir::Expr::Tuple(items) => items
      .iter()
      .map(|item| annotation_of(module, *item))
      .collect(),
    _ => vec![annotation_of(module, index)],
  }
}

/// Expression `expr` of a stub, read as an annotation: what a base class's type arguments
/// are written as.
fn annotation_of(module: &hir::Module, expr: hir::ExprId) -> hir::Annotation {
  use hir::Annotation;
  match &module.exprs[expr] {
    hir::Expr::Name(name) => Annotation::Name(name.clone()),
    hir::Expr::Attribute { .. } => {
      dotted(module, expr).map_or(Annotation::Unknown, Annotation::Qualified)
    }
    hir::Expr::None => Annotation::None,

    hir::Expr::Subscript { object, index } => {
      let name = match annotation_of(module, *object) {
        Annotation::Name(name) => name,
        Annotation::Qualified(name) => match hir::last(&name) {
          short @ ("List" | "Set" | "FrozenSet" | "Dict" | "Tuple" | "Optional" | "Union"
          | "Callable" | "Iterable" | "Iterator" | "Sequence" | "Collection"
          | "Generator") => short.to_string(),
          _ => name,
        },
        _ => return Annotation::Unknown,
      };
      Annotation::Generic(name, type_arguments(module, *index))
    }
    hir::Expr::List(items) => Annotation::List(
      items
        .iter()
        .map(|item| annotation_of(module, *item))
        .collect(),
    ),
    _ => Annotation::Unknown,
  }
}

/// Whether stub class `class` has a method it declares abstract.
fn is_abstract(module: &hir::Module, class: &'static hir::ClassDef) -> bool {
  let mut stmts = Vec::new();
  flat(&class.body, &mut stmts);
  stmts.iter().any(|stmt| {
    let hir::Stmt::FunctionDef(def) = stmt else {
      return false;
    };
    def.decorators.iter().any(|call| {
      let hir::Expr::Call { callee, .. } = &module.exprs[*call] else {
        return false;
      };
      match &module.exprs[*callee] {
        hir::Expr::Name(name) => name == "abstractmethod",
        hir::Expr::Attribute { attr, .. } => attr == "abstractmethod",
        _ => false,
      }
    })
  })
}

/// `a.b.c` written as names and attributes, as a dotted name.
fn dotted(module: &hir::Module, expr: hir::ExprId) -> Option<String> {
  match &module.exprs[expr] {
    hir::Expr::Name(name) => Some(name.clone()),
    hir::Expr::Attribute { object, attr } => Some(format!("{}.{attr}", dotted(module, *object)?)),
    _ => None,
  }
}
