//! Module-level collections the file only ever reads.
//!
//! A dict, list or set changes only through an operation applied to it: an item stored or
//! deleted, a method that changes it, or code it is handed to (Built-in Types, "Mapping Types",
//! "Mutable Sequence Types", "Set Types"). A function body reads a module-level name when it runs
//! (4.2.2), so what such an object holds then is what the code between its making and that
//! moment did to it. When the name is bound once, to a display or to a new `dict`, `list` or `set` or
//! object of a class of the file's built on `dict`, and every place in the file that names it only
//! reads from it (an item, `.get()`, `in`, going through it, a builtin that copies or measures it, a
//! function of the file's that does no more with it), nothing in the file can have changed it: it
//! holds what it was made with. Whether other files may reach it is for the checker to say, from
//! [`mentioned_names`] and [`imports_only_read`].

use ruff_python_ast::visitor::{self, Visitor};
use ruff_python_ast::{self as ast, ExprContext};
use rustc_hash::FxHashSet as HashSet;

/// Methods of dict, list and set that do not change the object.
const READING_METHODS: &[&str] = &[
  "get", "keys", "values", "items", "copy", "count", "index", "__contains__", "__getitem__",
  "__len__", "__iter__", "issubset", "issuperset", "isdisjoint", "union", "intersection",
  "difference", "symmetric_difference",
];

/// Those that do.
const CHANGING_METHODS: &[&str] = &[
  "append", "extend", "insert", "remove", "pop", "popitem", "clear", "sort", "reverse", "update", "setdefault",
  "add", "discard", "intersection_update", "difference_update", "symmetric_difference_update",
];

/// What reading from an object of a class built on `dict` may run of the class's.
const READING_HOOKS: &[&str] = &[
  "__getattr__", "__getattribute__", "__getitem__", "__missing__", "__contains__", "__iter__", "__len__",
  "__bool__", "__eq__", "__ne__", "__repr__", "__str__", "__reversed__",
];

/// Builtins that only read what they are given (or copy it): they keep no hold of it that can
/// change it later.
const READING_BUILTINS: &[&str] = &[
  "len", "sorted", "list", "tuple", "set", "frozenset", "dict", "any", "all", "min", "max", "sum",
  "enumerate", "zip", "iter", "reversed", "repr", "str", "bool", "isinstance", "print", "map",
  "filter", "reveal_type",
];

/// A module-level collection the file only reads from.
#[derive(Debug, Clone)]
pub struct OnlyRead {
  pub name: String,
  /// What the class of the file's it is an object of defines: such an attribute read from it is no key
  /// of its own.
  pub class_defines: Vec<String>,
  /// The attributes read from it.
  pub read: Vec<String>,
  /// The class of the file's it is an object of, if it is one of such a class.
  pub class: Option<String>,
}

/// Whether what is read from an object of a class built on `dict`, by a key or an attribute, is for the
/// class's `name` to say.
pub fn answers_reads(name: &str) -> bool {
  matches!(name, "__getattr__" | "__getattribute__" | "__getitem__" | "__missing__" | "__contains__" | "get")
}

/// What a file is known to bind, for [`table_uses`].
pub(crate) struct Bound<'n> {
  /// The names bound at module level: a builtin one of them stands for is not the builtin.
  pub module_names: &'n [String],
  /// Those bound more than once there.
  pub rebound: &'n [String],
  /// Those a function binds through `global`, or as its own.
  pub in_functions: [&'n [String]; 2],
}

impl Bound<'_> {
  fn at_module_level(&self, name: &str) -> bool {
    self.module_names.iter().any(|bound| bound == name)
  }

  /// Whether `name` is one thing wherever the file says it.
  fn once(&self, name: &str) -> bool {
    let among = |names: &[String]| names.iter().any(|bound| bound == name);
    !among(self.rebound) && !self.in_functions.iter().any(|names| among(names))
  }
}

/// See [`crate::Module::only_read`], [`crate::Module::imports_only_read`] and
/// [`crate::Module::modules_as_values`].
#[derive(Default)]
pub(crate) struct TableUses {
  pub only_read: Vec<OnlyRead>,
  pub imports_only_read: Vec<(String, Vec<String>)>,
  pub modules_as_values: Vec<String>,
}

pub(crate) fn table_uses(body: &[ast::Stmt], bound: &Bound) -> TableUses {
  let mut tables: Vec<OnlyRead> = Vec::new();
  for stmt in body {
    let (target, value) = match stmt {
      ast::Stmt::Assign(assign) if assign.targets.len() == 1 => (&assign.targets[0], &*assign.value),
      ast::Stmt::AnnAssign(ast::StmtAnnAssign {
        target,
        value: Some(value),
        ..
      }) => (&**target, &**value),
      _ => continue,
    };
    if let ast::Expr::Name(name) = target
      && let Some((class, class_defines)) = makes_collection(value, body, bound)
      && bound.once(name.id.as_str())
    {
      tables.push(OnlyRead {
        name: name.id.as_str().to_string(),
        class_defines,
        class,
        read: Vec::new(),
      });
    }
  }

  let mut uses = Uses::new(bound);
  for stmt in body {
    match stmt {
      // The binding itself: its value is read like anything else.
      ast::Stmt::Assign(assign)
        if assign.targets.len() == 1 && matches!(&assign.targets[0], ast::Expr::Name(_)) =>
      {
        uses.visit_expr(&assign.value);
      }
      ast::Stmt::AnnAssign(ast::StmtAnnAssign {
        target,
        value: Some(value),
        annotation,
        ..
      }) if matches!(&**target, ast::Expr::Name(_)) => {
        uses.visit_expr(value);
        uses.visit_expr(annotation);
      }
      stmt => uses.visit_stmt(stmt),
    }
  }

  uses.attributes.sort_unstable();
  uses.attributes.dedup();
  let uses = uses;
  let changed_by_passing = |name: &str| {
    uses.passed.iter().any(|(passed, function, at)| {
      let shadowed = uses.escaped.contains(function) || uses.params.contains(function);
      *passed == name && (shadowed || !function_only_reads(body, function, *at, bound))
    })
  };
  let read_from = |name: &str| -> Vec<String> {
    let first = uses.attributes.partition_point(|(of, _)| *of < name);
    uses.attributes[first..].iter().take_while(|(of, _)| *of == name).map(|(_, attr)| attr.to_string()).collect()
  };
  let only_read =
    |name: &str| !uses.escaped.contains(name) && !uses.called.contains(name) && !changed_by_passing(name);

  for table in &mut tables {
    table.read = read_from(&table.name);
  }
  tables.retain(|table| {
    only_read(&table.name)
      // A class that is only ever called is not changed.
      && !table.class.as_deref().is_some_and(|class| {
        uses.escaped.contains(class)
          || uses.attributes.iter().any(|(of, _)| *of == class)
          || uses.passed.iter().any(|(passed, ..)| *passed == class)
      })
      && !table.class_defines.iter().any(|defined| table.read.contains(defined))
  });

  let mut imports_only_read: Vec<(String, Vec<String>)> = uses
    .imported
    .iter()
    .filter(|(name, of)| name == of && *name != "*" && only_read(name))
    .map(|(name, _)| (name.to_string(), read_from(name)))
    .collect();
  imports_only_read.sort();
  imports_only_read.dedup();

  let used = |name: &str| uses.escaped.contains(name) || uses.passed.iter().any(|(passed, ..)| *passed == name);
  // `importlib.import_module(name)`, `sys.modules[name]`, `inspect.getmodule(object)`. And a star import may
  // bind any name to a module.
  let otherwise = |name: &str| matches!(name, "import_module" | "__import__" | "modules" | "getmodule");
  let star = uses.imported.iter().any(|(_, name)| *name == "*");
  let mut as_values: HashSet<&str> = uses.attribute_names.clone();
  if uses.imported.iter().any(|(_, name)| otherwise(name))
    || as_values.iter().any(|name| otherwise(name))
    || uses.called.contains("__import__")
    || used("__import__")
  {
    as_values.insert("*");
  }
  if star {
    as_values.extend(uses.escaped.iter().copied());
    as_values.extend(uses.passed.iter().map(|(passed, ..)| *passed));
  }
  as_values.extend(uses.imported.iter().filter(|(bound, _)| used(bound)).map(|(_, name)| *name));
  let mut modules_as_values: Vec<String> = as_values.into_iter().map(str::to_string).collect();
  modules_as_values.sort_unstable();
  TableUses { only_read: tables, imports_only_read, modules_as_values }
}

/// Whether the file's function `function` only reads from what it is given at place `at`.
fn function_only_reads(body: &[ast::Stmt], function: &str, at: usize, bound: &Bound) -> bool {
  bound.at_module_level(function)
    && bound.once(function)
    && body.iter().any(|stmt| {
      matches!(stmt, ast::Stmt::FunctionDef(def)
        if def.name.as_str() == function && def.decorator_list.is_empty() && param_only_read(def, at, bound))
    })
}

/// Whether `def` only reads from what it is given for its parameter at place `at`.
fn param_only_read(def: &ast::StmtFunctionDef, at: usize, bound: &Bound) -> bool {
  let Some(param) = def.parameters.posonlyargs.iter().chain(&def.parameters.args).nth(at) else {
    return false;
  };
  let name = param.parameter.name.as_str();
  let mut uses = Uses::new(bound);
  uses.visit_body(&def.body);
  // `super().pop(key)` is done to what the method was called on.
  ![name, "super"].iter().any(|name| {
    uses.escaped.contains(name)
      || uses.called.contains(name)
      || uses.attributes.iter().any(|(of, _)| of == name)
      || uses.passed.iter().any(|(passed, ..)| passed == name)
  })
}

/// Whether `value` makes a new collection, which nothing else holds: a display, `dict(...)` and the like, or
/// a call of a class of the file's built on `dict`. With what that class defines.
fn makes_collection(
  value: &ast::Expr,
  body: &[ast::Stmt],
  bound: &Bound,
) -> Option<(Option<String>, Vec<String>)> {
  match value {
    ast::Expr::Dict(_) | ast::Expr::List(_) | ast::Expr::Set(_) => Some((None, Vec::new())),
    ast::Expr::Call(call) => {
      let ast::Expr::Name(made) = &*call.func else {
        return None;
      };
      let made = made.id.as_str();
      match bound.at_module_level(made) {
        false => matches!(made, "dict" | "list" | "set").then(|| (None, Vec::new())),
        true if !bound.once(made) => None,
        true => body.iter().find_map(|stmt| match stmt {
          ast::Stmt::ClassDef(class) if class.name.as_str() == made => {
            plain_dict_class(class, bound).map(|defines| (Some(made.to_string()), defines))
          }
          _ => None,
        }),
      }
    }
    _ => None,
  }
}

/// What `class` defines, where it is built on `dict` alone, makes its objects as `dict` does, and changes
/// none by reading from it.
fn plain_dict_class(class: &ast::StmtClassDef, bound: &Bound) -> Option<Vec<String>> {
  let arguments = class.arguments.as_ref()?;
  let on_dict = matches!(&*arguments.args, [ast::Expr::Name(base)] if base.id.as_str() == "dict")
    && !bound.at_module_level("dict");
  if !on_dict || !arguments.keywords.is_empty() || !class.decorator_list.is_empty() {
    return None;
  }
  let mut defines = Vec::new();
  for stmt in &class.body {
    match stmt {
      ast::Stmt::FunctionDef(method) => {
        let name = method.name.as_str();
        let reads = READING_METHODS.contains(&name) || READING_HOOKS.contains(&name);
        if matches!(name, "__init__" | "__new__")
          || reads && (!method.decorator_list.is_empty() || !param_only_read(method, 0, bound))
        {
          return None;
        }
        defines.push(name.to_string());
      }
      ast::Stmt::Pass(_) => {}
      ast::Stmt::Expr(expr) if matches!(&*expr.value, ast::Expr::StringLiteral(_)) => {}
      _ => return None,
    }
  }
  Some(defines)
}

/// Whether `stmt` says which names a star import takes (`__all__ = [...]`), which reaches nothing.
fn lists_exports(stmt: &ast::Stmt) -> bool {
  let named = |target: &ast::Expr| matches!(target, ast::Expr::Name(name) if name.id.as_str() == "__all__");
  match stmt {
    ast::Stmt::Assign(assign) => assign.targets.iter().all(named),
    ast::Stmt::AugAssign(assign) => named(&assign.target),
    _ => false,
  }
}

/// Every attribute name the file writes anywhere (`x.name`, read or set), and every name it
/// imports from a module by name, but for `only_read` (see [`imports_only_read`]): how another file
/// can reach a module-level name of this one.
pub(crate) fn mentioned_names(body: &[ast::Stmt], only_read: &[(String, Vec<String>)]) -> Vec<String> {
  let mut found = Mentions(Vec::new(), only_read);
  for stmt in body.iter().filter(|stmt| !lists_exports(stmt)) {
    found.visit_stmt(stmt);
  }
  let mut names = found.0;
  names.sort();
  names.dedup();
  names
}

struct Mentions<'n>(Vec<String>, &'n [(String, Vec<String>)]);

impl<'a> Visitor<'a> for Mentions<'_> {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    if let ast::Stmt::ImportFrom(import) = stmt {
      let only_read = |name: &str| self.1.iter().any(|(read, _)| read == name);
      let names = import.names.iter().filter(|alias| alias.asname.is_some() || !only_read(alias.name.as_str()));
      self.0.extend(names.map(|alias| alias.name.as_str().to_string()));
    }
    visitor::walk_stmt(self, stmt);
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    if let ast::Expr::Attribute(attribute) = expr {
      self.0.push(attribute.attr.as_str().to_string());
    }
    // `getattr(module, "name")` and the like name it in a string.
    if let ast::Expr::StringLiteral(literal) = expr {
      let text = literal.value.to_str();
      if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        self.0.push(text.to_string());
      }
    }
    visitor::walk_expr(self, expr);
  }
}

/// The names some place in the file uses other than by reading from what they hold.
struct Uses<'a, 'n> {
  escaped: HashSet<&'a str>,
  /// The names called: what an object of a class may do when it is called is not looked at.
  called: HashSet<&'a str>,
  /// The names passed to a function by a name of its own, with the function and the place.
  passed: Vec<(&'a str, &'a str, usize)>,
  /// The names of parameters.
  params: HashSet<&'a str>,
  /// The attributes read from each name, but for the methods of the builtin collections.
  attributes: Vec<(&'a str, &'a str)>,
  /// Every attribute read, from anything.
  attribute_names: HashSet<&'a str>,
  /// What each name an import binds is, by the last part of its name.
  imported: Vec<(&'a str, &'a str)>,
  bound: &'n Bound<'n>,
}

impl<'a, 'n> Uses<'a, 'n> {
  fn new(bound: &'n Bound<'n>) -> Self {
    Uses {
      escaped: HashSet::default(),
      called: HashSet::default(),
      passed: Vec::new(),
      params: HashSet::default(),
      attributes: Vec::new(),
      attribute_names: HashSet::default(),
      imported: Vec::new(),
      bound,
    }
  }

  /// `expr` is read from where it stands: a name there is not handed on.
  fn read(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Name(name) if name.ctx == ExprContext::Load => {}
      ast::Expr::Starred(starred) => self.read(&starred.value),
      expr => self.visit_expr(expr),
    }
  }

  fn read_attribute(&mut self, name: &'a str, attr: &'a str) {
    if READING_METHODS.contains(&attr) || CHANGING_METHODS.contains(&attr) || attr.starts_with("__") {
      self.escaped.insert(name);
    } else {
      self.attributes.push((name, attr));
    }
  }

  fn reading_builtin(&self, func: &ast::Expr) -> bool {
    matches!(func, ast::Expr::Name(name)
      if READING_BUILTINS.contains(&name.id.as_str()) && !self.bound.at_module_level(name.id.as_str()))
  }
}

impl<'a> Visitor<'a> for Uses<'a, '_> {
  fn visit_parameters(&mut self, parameters: &'a ast::Parameters) {
    self.params.extend(parameters.iter().map(|param| param.name().as_str()));
    visitor::walk_parameters(self, parameters);
  }

  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      ast::Stmt::For(for_stmt) => {
        self.read(&for_stmt.iter);
        self.visit_expr(&for_stmt.target);
        self.visit_body(&for_stmt.body);
        self.visit_body(&for_stmt.orelse);
      }
      ast::Stmt::Global(global) => {
        self.escaped.extend(global.names.iter().map(|name| name.as_str()));
      }
      ast::Stmt::Nonlocal(nonlocal) => {
        self.escaped.extend(nonlocal.names.iter().map(|name| name.as_str()));
      }
      ast::Stmt::Import(import) => {
        for alias in &import.names {
          let name = alias.name.as_str();
          let first = name.split('.').next().unwrap_or(name);
          self.imported.push(match &alias.asname {
            Some(bound) => (bound.as_str(), name.rsplit('.').next().unwrap_or(name)),
            None => (first, first),
          });
        }
      }
      ast::Stmt::ImportFrom(import) => {
        for alias in &import.names {
          let bound = alias.asname.as_ref().unwrap_or(&alias.name);
          self.imported.push((bound.as_str(), alias.name.as_str()));
        }
      }
      _ => visitor::walk_stmt(self, stmt),
    }
  }

  fn visit_comprehension(&mut self, comprehension: &'a ast::Comprehension) {
    self.read(&comprehension.iter);
    self.visit_expr(&comprehension.target);
    for condition in &comprehension.ifs {
      self.visit_expr(condition);
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      // Anywhere else: handed on, bound, or deleted.
      ast::Expr::Name(name) => {
        self.escaped.insert(name.id.as_str());
      }
      ast::Expr::Subscript(subscript) if subscript.ctx == ExprContext::Load => {
        self.read(&subscript.value);
        self.visit_expr(&subscript.slice);
      }
      // An attribute that is none of the collection's own is one its class gives, or answers for.
      ast::Expr::Attribute(attribute)
        if attribute.ctx == ExprContext::Load
          && let ast::Expr::Name(name) = &*attribute.value =>
      {
        self.attribute_names.insert(attribute.attr.as_str());
        self.read_attribute(name.id.as_str(), attribute.attr.as_str());
      }
      ast::Expr::Call(call) => {
        let function = match &*call.func {
          ast::Expr::Name(function) => Some(function.id.as_str()),
          _ => None,
        };
        match &*call.func {
          ast::Expr::Attribute(method) if READING_METHODS.contains(&method.attr.as_str()) => {
            self.attribute_names.insert(method.attr.as_str());
            self.read(&method.value);
          }
          // `getattr(NAME, "attr")` reads as `NAME.attr` does.
          ast::Expr::Name(function)
            if matches!(function.id.as_str(), "getattr" | "hasattr")
              && !self.bound.at_module_level(function.id.as_str())
              && call.arguments.keywords.is_empty()
              && let [ast::Expr::Name(name), ast::Expr::StringLiteral(attr), rest @ ..] = &*call.arguments.args =>
          {
            self.read_attribute(name.id.as_str(), attr.value.to_str());
            rest.iter().for_each(|default| self.visit_expr(default));
            return;
          }
          func if self.reading_builtin(func) => {
            for argument in call.arguments.args.iter() {
              self.read(argument);
            }
            for keyword in call.arguments.keywords.iter() {
              self.visit_expr(&keyword.value);
            }
            return;
          }
          ast::Expr::Name(function) => {
            self.called.insert(function.id.as_str());
          }
          func => self.visit_expr(func),
        }
        // `f(*items)` and `f(**mapping)` hand on copies.
        let starred = call.arguments.args.iter().any(|argument| matches!(argument, ast::Expr::Starred(_)));
        for (at, argument) in call.arguments.args.iter().enumerate() {
          match argument {
            ast::Expr::Starred(starred) => self.read(&starred.value),
            ast::Expr::Name(name) if !starred && let Some(function) = function => {
              self.passed.push((name.id.as_str(), function, at));
            }
            argument => self.visit_expr(argument),
          }
        }
        for keyword in call.arguments.keywords.iter() {
          match keyword.arg {
            None => self.read(&keyword.value),
            Some(_) => self.visit_expr(&keyword.value),
          }
        }
      }
      ast::Expr::Compare(compare) => {
        for operand in compare.operands.iter() {
          self.read(operand);
        }
      }
      // `{**mapping}`, `[*items]`: copies.
      ast::Expr::Dict(dict) => {
        for item in &dict.items {
          match &item.key {
            None => self.read(&item.value),
            Some(key) => {
              self.visit_expr(key);
              self.visit_expr(&item.value);
            }
          }
        }
      }
      ast::Expr::List(ast::ExprList { elts, .. })
      | ast::Expr::Tuple(ast::ExprTuple { elts, .. })
      | ast::Expr::Set(ast::ExprSet { elts, .. }) => {
        for element in elts {
          match element {
            ast::Expr::Starred(starred) => self.read(&starred.value),
            element => self.visit_expr(element),
          }
        }
      }
      ast::Expr::Attribute(attribute) => {
        if attribute.ctx == ExprContext::Load {
          self.attribute_names.insert(attribute.attr.as_str());
        }
        self.visit_expr(&attribute.value);
      }
      _ => visitor::walk_expr(self, expr),
    }
  }
}

/// Module-level names bound by a statement that may run more than once, or deleted: bound
/// inside a module-level `for` or `while` (its target too), or named by `del` anywhere in the
/// file. What such a name holds is not fixed by its one binding statement.
pub(crate) fn unsteady_names(body: &[ast::Stmt]) -> Vec<String> {
  fn in_loops(stmt: &ast::Stmt, looping: bool, found: &mut Vec<String>) {
    fn body_of(stmt: &ast::Stmt) -> Vec<&ast::Stmt> {
      match stmt {
        ast::Stmt::If(branch) => branch
          .body
          .iter()
          .chain(branch.elif_else_clauses.iter().flat_map(|clause| clause.body.iter()))
          .collect(),
        ast::Stmt::Try(block) => block
          .body
          .iter()
          .chain(block.handlers.iter().flat_map(|handler| match handler {
            ast::ExceptHandler::ExceptHandler(handler) => handler.body.iter(),
          }))
          .chain(block.orelse.iter())
          .chain(block.finalbody.iter())
          .collect(),
        ast::Stmt::With(with) => with.body.iter().collect(),
        ast::Stmt::Match(matched) => matched.cases.iter().flat_map(|case| case.body.iter()).collect(),
        ast::Stmt::For(for_stmt) => for_stmt.body.iter().chain(for_stmt.orelse.iter()).collect(),
        ast::Stmt::While(while_stmt) => while_stmt.body.iter().chain(while_stmt.orelse.iter()).collect(),
        _ => Vec::new(),
      }
    }
    let looping = looping || matches!(stmt, ast::Stmt::For(_) | ast::Stmt::While(_));
    if looping {
      found.extend(crate::binds::bound_names(stmt).0);
    }
    for inner in body_of(stmt) {
      in_loops(inner, looping, found);
    }
  }
  let mut found = Vec::new();
  for stmt in body {
    in_loops(stmt, false, &mut found);
  }
  let mut deleted = Deleted(Vec::new());
  for stmt in body {
    deleted.visit_stmt(stmt);
  }
  found.extend(deleted.0);
  found.sort();
  found.dedup();
  found
}

struct Deleted(Vec<String>);

impl<'a> Visitor<'a> for Deleted {
  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    if let ast::Expr::Name(name) = expr
      && name.ctx == ExprContext::Del
    {
      self.0.push(name.id.as_str().to_string());
    }
    visitor::walk_expr(self, expr);
  }
}

/// The names the file's string literals may name an attribute by: one that is an identifier, or
/// the last part of a dotted one (`mock.patch("pkg.mod.NAME")`), sorted.
pub(crate) fn names_in_strings(body: &[ast::Stmt]) -> Vec<String> {
  struct Strings(Vec<String>);
  impl<'a> Visitor<'a> for Strings {
    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      if let ast::Expr::StringLiteral(literal) = expr {
        let text = literal.value.to_str();
        let last = text.rsplit('.').next().unwrap_or("");
        let dotted = text.split('.').all(|part| {
          !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        if dotted && !last.is_empty() {
          self.0.push(last.to_string());
        }
      }
      visitor::walk_expr(self, expr);
    }
  }
  let mut found = Strings(Vec::new());
  for stmt in body.iter().filter(|stmt| !lists_exports(stmt)) {
    found.visit_stmt(stmt);
  }
  let mut names = found.0;
  names.sort();
  names.dedup();
  names
}
