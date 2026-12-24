//! Facts about a piece of syntax that depend on Python's scoping: what an unmodelled statement
//! may rebind or mutate, and whether a function body makes it a generator.

use crate::Given;
use diagnostics::Ranged;
use ruff_python_ast::visitor::{self, Visitor};
use ruff_python_ast::{self as ast, ExprContext};

/// Names `stmt` may bind (anywhere inside it, but not inside nested function or class bodies,
/// which have their own scope), plus names whose attributes or items it may assign.
pub(crate) fn bound_names(stmt: &ast::Stmt) -> (Vec<String>, Vec<String>) {
  let mut collector = Collector::default();
  collector.visit_stmt(stmt);
  (collector.names, collector.mutated)
}

/// The names `stmt` may bind (as [`bound_names`] gives them) other than by a plain import of a
/// module, `import a` or `import a.b` without `as`: that binds `a` to the top-level module
/// itself (7.11), the same module each time, never anything else.
pub(crate) fn bound_names_otherwise(stmt: &ast::Stmt) -> Vec<String> {
  let mut collector = Collector::default();
  collector.visit_stmt(stmt);
  collector.otherwise
}

#[derive(Default)]
struct Collector {
  /// Names bound.
  names: Vec<String>,
  /// Names bound other than by a plain import of a module (see [`bound_names_otherwise`]).
  otherwise: Vec<String>,
  /// Names whose attributes or items are assigned or deleted, which does not bind them.
  mutated: Vec<String>,
}

impl Collector {
  fn add(&mut self, name: &str) {
    self.add_imported(name);
    if !self.otherwise.iter().any(|existing| existing == name) {
      self.otherwise.push(name.to_string());
    }
  }

  /// `name`, bound by a plain import of a module.
  fn add_imported(&mut self, name: &str) {
    if !self.names.iter().any(|existing| existing == name) {
      self.names.push(name.to_string());
    }
  }

  fn add_identifier(&mut self, identifier: &Option<ast::Identifier>) {
    if let Some(identifier) = identifier {
      self.add(identifier.as_str());
    }
  }
}

fn is_write(ctx: ExprContext) -> bool {
  matches!(ctx, ExprContext::Store | ExprContext::Del)
}

impl<'a> Visitor<'a> for Collector {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      // The definition binds its name; its body is a separate scope.
      ast::Stmt::FunctionDef(def) => self.add(def.name.as_str()),
      ast::Stmt::ClassDef(def) => self.add(def.name.as_str()),
      // `name |= value` may change the object `name` holds in place, as well as rebind it.
      ast::Stmt::AugAssign(assign) => {
        if let ast::Expr::Name(name) = &*assign.target
          && !self
            .mutated
            .iter()
            .any(|existing| existing == name.id.as_str())
        {
          self.mutated.push(name.id.as_str().to_string());
        }
        visitor::walk_stmt(self, stmt);
      }
      ast::Stmt::Import(import) => {
        for alias in &import.names {
          // `import a.b` binds `a`, the top-level module; `import a.b as c` binds `c` to `a.b`.
          match &alias.asname {
            None => self.add_imported(alias.name.as_str().split('.').next().unwrap_or_default()),
            Some(asname) => self.add(asname.as_str()),
          }
        }
      }
      ast::Stmt::ImportFrom(import) => {
        for alias in &import.names {
          self.add(alias.asname.as_ref().unwrap_or(&alias.name).as_str());
        }
      }
      _ => visitor::walk_stmt(self, stmt),
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Name(name) if is_write(name.ctx) => self.add(name.id.as_str()),
      // `name.attr = ...` and `name[key] = ...` change what we know about `name`.
      ast::Expr::Attribute(ast::ExprAttribute { value, ctx, .. })
      | ast::Expr::Subscript(ast::ExprSubscript { value, ctx, .. })
        if is_write(*ctx) =>
      {
        if let ast::Expr::Name(name) = &**value
          && !self
            .mutated
            .iter()
            .any(|existing| existing == name.id.as_str())
        {
          self.mutated.push(name.id.as_str().to_string());
        }
      }
      // `(name := value)`
      ast::Expr::Named(named) => {
        if let ast::Expr::Name(name) = &*named.target {
          self.add(name.id.as_str());
        }
      }
      _ => {}
    }
    visitor::walk_expr(self, expr);
  }

  fn visit_except_handler(&mut self, handler: &'a ast::ExceptHandler) {
    let ast::ExceptHandler::ExceptHandler(inner) = handler;
    self.add_identifier(&inner.name);
    visitor::walk_except_handler(self, handler);
  }

  fn visit_pattern(&mut self, pattern: &'a ast::Pattern) {
    match pattern {
      ast::Pattern::MatchAs(pattern) => self.add_identifier(&pattern.name),
      ast::Pattern::MatchStar(pattern) => self.add_identifier(&pattern.name),
      ast::Pattern::MatchMapping(pattern) => self.add_identifier(&pattern.rest),
      _ => {}
    }
    visitor::walk_pattern(self, pattern);
  }
}

/// Every attribute name `body` assigns or deletes on anything, at any depth.
/// With `on_self` false, an attribute assigned on `self` is not counted.
pub(crate) fn assigned_attributes(body: &[ast::Stmt], on_self: bool) -> Vec<String> {
  let mut names: Vec<String> = Vec::new();
  for name in assigned_attributes_by_statement(body, on_self).into_iter().flatten() {
    if !names.contains(&name) {
      names.push(name);
    }
  }
  names
}

/// [`assigned_attributes`] for each statement of `body` on its own, in order, read as part of
/// all of `body` (a class one of them defines is still the class written in another).
pub(crate) fn assigned_attributes_by_statement(
  body: &[ast::Stmt],
  on_self: bool,
) -> Vec<Vec<String>> {
  find_assigned_attributes(body, on_self).by_statement
}

/// [`assigned_attributes_by_statement`] not counting `self`, split by when each is assigned: for
/// each statement, those it assigns outside the bodies of the functions it defines, which it
/// assigns as it runs; and for each function defined anywhere in `body`, by where its name
/// starts, those its body assigns (with the functions nested in it), which it assigns only
/// once it is called (8.7).
#[allow(clippy::type_complexity)]
pub(crate) fn assigned_attributes_by_run(
  body: &[ast::Stmt],
) -> (Vec<Vec<String>>, std::collections::HashMap<diagnostics::TextSize, Vec<String>>) {
  let found = find_assigned_attributes(body, false);
  (found.direct, found.by_def.into_iter().collect())
}

/// What `body` gives each attribute it assigns other than on `self` (as
/// [`assigned_attributes`] counts them): the literal, where an assignment gives one, and `None`
/// for any other way of setting it. One entry for each place the attribute is set.
pub(crate) fn attribute_values_not_on_self(body: &[ast::Stmt]) -> Vec<(String, Option<AttrLiteral>)> {
  find_assigned_attributes(body, false).values
}

/// Where `body` sets each attribute it assigns other than on `self` (as [`assigned_attributes`]
/// counts them): where the object starts, for an assignment or augmented assignment to
/// `object.name`, and `None` for any other way of setting it. One entry for each place.
pub(crate) fn attribute_sites_not_on_self(body: &[ast::Stmt]) -> Vec<(String, Option<diagnostics::TextSize>)> {
  find_assigned_attributes(body, false).sites
}

/// What [`find_assigned_attributes`] finds.
struct Found {
  /// [`attribute_sites_not_on_self`].
  sites: Vec<(String, Option<diagnostics::TextSize>)>,
  /// [`assigned_attributes_by_statement`].
  by_statement: Vec<Vec<String>>,
  /// For each statement, those of `by_statement` it assigns outside function bodies.
  direct: Vec<Vec<String>>,
  /// For each function, by where its name starts, those its body assigns.
  by_def: Vec<(diagnostics::TextSize, Vec<String>)>,
  /// [`attribute_values_not_on_self`].
  values: Vec<(String, Option<AttrLiteral>)>,
}

/// [`assigned_attributes_by_statement`], and the values given (see
/// [`attribute_values_not_on_self`]), and which function bodies assign each.
fn find_assigned_attributes(body: &[ast::Stmt], on_self: bool) -> Found {
  struct Finder {
    names: Vec<String>,
    /// Those of `names` assigned outside any function body.
    direct: Vec<String>,
    /// The functions whose bodies are being gone through, innermost last, each with where its
    /// name starts and what its body assigns so far.
    open: Vec<(diagnostics::TextSize, Vec<String>)>,
    /// Those gone through, with what their bodies assign.
    by_def: Vec<(diagnostics::TextSize, Vec<String>)>,
    on_self: bool,
    /// For each attribute assigned (as `names` counts them), the literal assigned, if it was
    /// assigned one with `=` or `setattr`; `None` for any other way of setting it.
    values: Vec<(String, Option<AttrLiteral>)>,
    /// For each of those, where the object it is set on starts, for `object.name = ...`.
    sites: Vec<(String, Option<diagnostics::TextSize>)>,
    /// The targets of the assignment being gone through, if it assigns a literal: that literal.
    literal: Option<(Vec<*const ast::Expr>, AttrLiteral)>,
    /// In a method of a metaclass (a class whose bases name `type`): its first parameter,
    /// the class being made. What it is given there is followed where the class is made.
    made: Option<String>,
    /// The classes the body being gone through defines with class statements of its own,
    /// innermost body last: what is assigned on one by its name is assigned on that class,
    /// where the class is followed, and not on anything else (peewee's `Meta.primary_key`).
    local_classes: Vec<Vec<String>>,
  }
  /// The names `body`'s own class statements bind, not those of functions or classes in it.
  fn classes_defined(body: &[ast::Stmt]) -> Vec<String> {
    let mut names = Vec::new();
    let mut pending: Vec<&ast::Stmt> = body.iter().collect();
    while let Some(stmt) = pending.pop() {
      match stmt {
        ast::Stmt::ClassDef(class) => names.push(class.name.as_str().to_string()),
        ast::Stmt::If(branch) => {
          pending.extend(&branch.body);
          for clause in &branch.elif_else_clauses {
            pending.extend(&clause.body);
          }
        }
        ast::Stmt::For(stmt) => pending.extend(stmt.body.iter().chain(&stmt.orelse)),
        ast::Stmt::While(stmt) => pending.extend(stmt.body.iter().chain(&stmt.orelse)),
        ast::Stmt::With(stmt) => pending.extend(&stmt.body),
        ast::Stmt::Try(stmt) => {
          pending.extend(stmt.body.iter().chain(&stmt.orelse).chain(&stmt.finalbody));
          for handler in &stmt.handlers {
            let ast::ExceptHandler::ExceptHandler(handler) = handler;
            pending.extend(&handler.body);
          }
        }
        _ => {}
      }
    }
    names
  }
  impl<'a> Visitor<'a> for Finder {
    fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
      match stmt {
        ast::Stmt::ClassDef(class)
          if !self.on_self
            && class
              .bases()
              .iter()
              .any(|base| matches!(base, ast::Expr::Name(name) if name.id.as_str() == "type")) =>
        {
          for base in class.bases() {
            self.visit_expr(base);
          }
          for keyword in class.keywords() {
            self.visit_expr(&keyword.value);
          }
          for decorator in &class.decorator_list {
            self.visit_expr(&decorator.expression);
          }
          for stmt in &class.body {
            match stmt {
              ast::Stmt::FunctionDef(method) => {
                let made = method
                  .parameters
                  .iter()
                  .next()
                  .map(|param| param.name().as_str().to_string());
                let outer = std::mem::replace(&mut self.made, made);
                self.open.push((method.name.range().start(), Vec::new()));
                visitor::walk_stmt(self, stmt);
                let closed = self.open.pop().expect("pushed above");
                self.by_def.push(closed);
                self.made = outer;
              }
              stmt => self.visit_stmt(stmt),
            }
          }
        }
        // An attribute given a literal: what it was given.
        ast::Stmt::Assign(assign) if attr_literal(&assign.value).is_some() => {
          let targets = assign.targets.iter().map(std::ptr::from_ref).collect();
          let literal = attr_literal(&assign.value).expect("checked by the guard");
          let outer = self.literal.replace((targets, literal));
          visitor::walk_stmt(self, stmt);
          self.literal = outer;
        }
        // A function nested in the method may take a parameter of the same name.
        ast::Stmt::FunctionDef(function) => {
          let outer = self.made.take();
          self.local_classes.push(classes_defined(&function.body));
          self.open.push((function.name.range().start(), Vec::new()));
          visitor::walk_stmt(self, stmt);
          let closed = self.open.pop().expect("pushed above");
          self.by_def.push(closed);
          self.local_classes.pop();
          self.made = outer;
        }
        ast::Stmt::ClassDef(_) => {
          let outer = self.made.take();
          visitor::walk_stmt(self, stmt);
          self.made = outer;
        }
        stmt => visitor::walk_stmt(self, stmt),
      }
    }

    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      let is_self = |object: &ast::Expr| {
        matches!(object, ast::Expr::Name(name)
          if name.id.as_str() == "self"
            || self.made.as_deref() == Some(name.id.as_str())
            || self
              .local_classes
              .last()
              .is_some_and(|classes| classes.iter().any(|class| class == name.id.as_str())))
      };
      let mut value = None;
      let mut site = None;
      let name = match expr {
        ast::Expr::Attribute(attribute)
          if attribute.ctx != ExprContext::Load && (self.on_self || !is_self(&attribute.value)) =>
        {
          if attribute.ctx == ExprContext::Store
            && let Some((targets, literal)) = &self.literal
            && targets.contains(&std::ptr::from_ref(expr))
          {
            value = Some(literal.clone());
          }
          if attribute.ctx == ExprContext::Store {
            site = Some(attribute.value.range().start());
          }
          Some(attribute.attr.as_str())
        }
        // `setattr(object, "name", value)`, `delattr(object, "name")`.
        ast::Expr::Call(call)
          if matches!(&*call.func, ast::Expr::Name(callee)
            if matches!(callee.id.as_str(), "setattr" | "delattr")) =>
        {
          let setattr = matches!(&*call.func, ast::Expr::Name(callee) if callee.id.as_str() == "setattr");
          if setattr {
            value = call.arguments.args.get(2).and_then(attr_literal);
          }
          match call.arguments.args.get(1) {
            Some(ast::Expr::StringLiteral(name)) => Some(name.value.to_str()),
            _ => None,
          }
        }
        _ => None,
      };
      if let Some(name) = name {
        self.values.push((name.to_string(), value));
        self.sites.push((name.to_string(), site));
        if !self.names.iter().any(|existing| existing == name) {
          self.names.push(name.to_string());
        }
        // What a function's body assigns, it assigns when it runs; the function nested in
        // another runs only once the other has run, and is called.
        let found = match self.open.last_mut() {
          Some((_, names)) => names,
          None => &mut self.direct,
        };
        if !found.iter().any(|existing| existing == name) {
          found.push(name.to_string());
        }
        let len = self.open.len();
        for (_, names) in self.open.iter_mut().take(len.saturating_sub(1)) {
          if !names.iter().any(|existing| existing == name) {
            names.push(name.to_string());
          }
        }
      }
      visitor::walk_expr(self, expr);
    }
  }
  let mut finder = Finder {
    names: Vec::new(),
    direct: Vec::new(),
    open: Vec::new(),
    by_def: Vec::new(),
    on_self,
    values: Vec::new(),
    sites: Vec::new(),
    literal: None,
    made: None,
    local_classes: vec![classes_defined(body)],
  };
  let mut by_statement = Vec::new();
  let mut direct = Vec::new();
  for stmt in body {
    finder.visit_stmt(stmt);
    by_statement.push(std::mem::take(&mut finder.names));
    direct.push(std::mem::take(&mut finder.direct));
  }
  Found {
    sites: finder.sites,
    by_statement,
    direct,
    by_def: finder.by_def,
    values: finder.values,
  }
}

/// A literal an attribute is given, which says what it holds wherever it was set so.
#[derive(Debug, Clone, PartialEq)]
pub enum AttrLiteral {
  None,
  Bool(bool),
  Int(i64),
  Str(String),
}

/// The literal `expr` is, if it is `None`, a bool, an integer or a string written out.
fn attr_literal(expr: &ast::Expr) -> Option<AttrLiteral> {
  match expr {
    ast::Expr::NoneLiteral(_) => Some(AttrLiteral::None),
    ast::Expr::BooleanLiteral(value) => Some(AttrLiteral::Bool(value.value)),
    ast::Expr::NumberLiteral(number) => match &number.value {
      ast::Number::Int(value) => value.as_i64().map(AttrLiteral::Int),
      _ => None,
    },
    ast::Expr::StringLiteral(text) => Some(AttrLiteral::Str(text.value.to_str().to_string())),
    _ => None,
  }
}

/// Every attribute name `body` assigns or deletes on `self` where that `self` is not the first
/// parameter of a method (a function written in a class body whose first parameter is `self`),
/// in the method or in a function nested in it that keeps the name: in a module-level function
/// that takes `self`, say, or a nested one that takes its own. What a method assigns on its
/// `self` is given to objects of its class; these may be given to anything.
pub(crate) fn assigned_on_self_outside_methods(body: &[ast::Stmt]) -> Vec<String> {
  struct Finder {
    names: Vec<String>,
    /// Whether `self` here is a method's first parameter.
    in_method: bool,
  }
  fn takes_self(parameters: &ast::Parameters) -> bool {
    parameters
      .iter()
      .any(|param| param.name().as_str() == "self")
  }
  impl Finder {
    fn record(&mut self, name: &str) {
      if !self.in_method && !self.names.iter().any(|existing| existing == name) {
        self.names.push(name.to_string());
      }
    }

    fn with(&mut self, in_method: bool, walk: impl FnOnce(&mut Self)) {
      let outer = std::mem::replace(&mut self.in_method, in_method);
      walk(self);
      self.in_method = outer;
    }
  }
  impl<'a> Visitor<'a> for Finder {
    fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
      match stmt {
        ast::Stmt::ClassDef(class) => {
          for decorator in &class.decorator_list {
            self.visit_decorator(decorator);
          }
          if let Some(arguments) = &class.arguments {
            self.visit_arguments(arguments);
          }
          self.with(false, |finder| {
            for stmt in &class.body {
              match stmt {
                ast::Stmt::FunctionDef(method)
                  if method
                    .parameters
                    .posonlyargs
                    .iter()
                    .chain(&method.parameters.args)
                    .next()
                    .is_some_and(|first| first.parameter.name.as_str() == "self") =>
                {
                  finder.with(true, |finder| finder.visit_body(&method.body));
                }
                stmt => finder.visit_stmt(stmt),
              }
            }
          });
        }
        // Its own `self` is another object.
        ast::Stmt::FunctionDef(function) if takes_self(&function.parameters) => {
          self.with(false, |finder| finder.visit_body(&function.body));
        }
        _ => visitor::walk_stmt(self, stmt),
      }
    }

    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      let is_self =
        |object: &ast::Expr| matches!(object, ast::Expr::Name(name) if name.id.as_str() == "self");
      match expr {
        ast::Expr::Lambda(lambda) if lambda.parameters.as_deref().is_some_and(takes_self) => {
          self.with(false, |finder| visitor::walk_expr(finder, expr));
          return;
        }
        ast::Expr::Attribute(attribute)
          if attribute.ctx != ExprContext::Load && is_self(&attribute.value) =>
        {
          self.record(attribute.attr.as_str());
        }
        // `setattr(self, "name", value)`, `delattr(self, "name")`.
        ast::Expr::Call(call)
          if matches!(&*call.func, ast::Expr::Name(callee)
            if matches!(callee.id.as_str(), "setattr" | "delattr"))
            && call.arguments.args.first().is_some_and(is_self) =>
        {
          if let Some(ast::Expr::StringLiteral(name)) = call.arguments.args.get(1) {
            self.record(name.value.to_str());
          }
        }
        _ => {}
      }
      visitor::walk_expr(self, expr);
    }
  }
  let mut finder = Finder {
    names: Vec::new(),
    in_method: false,
  };
  finder.visit_body(body);
  finder.names
}

/// Whether the statement has a `return` of its own in it, not counting those of functions or
/// classes nested in it.
pub(crate) fn contains_return(stmt: &ast::Stmt) -> bool {
  struct ReturnFinder {
    found: bool,
  }
  impl<'a> Visitor<'a> for ReturnFinder {
    fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
      match stmt {
        ast::Stmt::Return(_) => self.found = true,
        ast::Stmt::FunctionDef(_) | ast::Stmt::ClassDef(_) => {}
        _ => visitor::walk_stmt(self, stmt),
      }
    }
  }
  let mut finder = ReturnFinder { found: false };
  finder.visit_stmt(stmt);
  finder.found
}

/// Whether a function with this body is a generator: it has a `yield` of its own, not counting
/// those of functions, lambdas or classes nested in it.
/// Whether `body`, or a function, class or lambda nested in it, sets something on a module it
/// reads out of `sys.modules`: an attribute (`sys.modules[name].attr = value`), through
/// `setattr` or `delattr`, or through the module's `__dict__` or `vars()`; directly or
/// through a name bound to the read (`module = sys.modules[name]`). Reading a module out of
/// it and handing it on, or replacing an entry, is not counted: what is handed a module reads
/// from it far more often than it binds names on it, as for `importlib.import_module`.
pub(crate) fn writes_through_sys_modules(body: &[ast::Stmt], nested: bool) -> bool {
  let mut aliases = AliasFinder {
    names: Vec::new(),
    nested,
  };
  for stmt in body {
    aliases.visit_stmt(stmt);
  }
  let mut finder = SysModulesWrites {
    aliases: aliases.names,
    nested,
    found: false,
  };
  for stmt in body {
    finder.visit_stmt(stmt);
  }
  finder.found
}

/// [`writes_through_sys_modules`], for a lambda's body.
pub(crate) fn expr_writes_through_sys_modules(expr: &ast::Expr) -> bool {
  let mut finder = SysModulesWrites {
    aliases: Vec::new(),
    nested: true,
    found: false,
  };
  finder.visit_expr(expr);
  finder.found
}

/// `sys.modules`, written out.
fn is_sys_modules(expr: &ast::Expr) -> bool {
  matches!(expr, ast::Expr::Attribute(attribute)
    if attribute.attr.as_str() == "modules"
      && matches!(&*attribute.value, ast::Expr::Name(object) if object.id.as_str() == "sys"))
}

/// Whether `expr` mentions `sys.modules` anywhere.
fn mentions_sys_modules(expr: &ast::Expr) -> bool {
  struct Finder(bool);
  impl<'a> Visitor<'a> for Finder {
    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      if is_sys_modules(expr) {
        self.0 = true;
      } else if !self.0 {
        visitor::walk_expr(self, expr);
      }
    }
  }
  let mut finder = Finder(false);
  finder.visit_expr(expr);
  finder.0
}

/// The names bound to something read out of `sys.modules`: `module = sys.modules[name]`,
/// `for module in sys.modules.values()`. In the bodies of functions and lambdas nested in the
/// code too, if `nested`.
struct AliasFinder {
  names: Vec<String>,
  nested: bool,
}

impl AliasFinder {
  fn bind(&mut self, target: &ast::Expr) {
    match target {
      ast::Expr::Name(name) => self.names.push(name.id.as_str().to_string()),
      ast::Expr::Tuple(tuple) => tuple.elts.iter().for_each(|element| self.bind(element)),
      ast::Expr::List(list) => list.elts.iter().for_each(|element| self.bind(element)),
      ast::Expr::Starred(starred) => self.bind(&starred.value),
      _ => {}
    }
  }
}

impl<'a> Visitor<'a> for AliasFinder {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    if !self.nested && matches!(stmt, ast::Stmt::FunctionDef(_)) {
      return;
    }
    match stmt {
      ast::Stmt::Assign(assign) if mentions_sys_modules(&assign.value) => {
        assign.targets.iter().for_each(|target| self.bind(target));
      }
      ast::Stmt::AnnAssign(assign)
        if assign.value.as_deref().is_some_and(mentions_sys_modules) =>
      {
        self.bind(&assign.target);
      }
      ast::Stmt::For(for_) if mentions_sys_modules(&for_.iter) => self.bind(&for_.target),
      _ => {}
    }
    visitor::walk_stmt(self, stmt);
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    if !self.nested && matches!(expr, ast::Expr::Lambda(_)) {
      return;
    }
    if let ast::Expr::Named(named) = expr
      && mentions_sys_modules(&named.value)
    {
      self.bind(&named.target);
    }
    visitor::walk_expr(self, expr);
  }

  fn visit_comprehension(&mut self, comprehension: &'a ast::Comprehension) {
    if mentions_sys_modules(&comprehension.iter) {
      self.bind(&comprehension.target);
    }
    visitor::walk_comprehension(self, comprehension);
  }
}

/// What [`writes_through_sys_modules`] looks for. In the bodies of functions and lambdas
/// nested in the code too, if `nested`: not for the code a module runs as it is imported.
struct SysModulesWrites {
  aliases: Vec<String>,
  nested: bool,
  found: bool,
}

impl SysModulesWrites {
  /// Whether `expr` is, or is reached from, a module read out of `sys.modules`.
  fn is_from_module(&self, expr: &ast::Expr) -> bool {
    match expr {
      ast::Expr::Name(name) => self.aliases.iter().any(|alias| alias == name.id.as_str()),
      ast::Expr::Attribute(attribute) => {
        is_sys_modules(expr) || self.is_from_module(&attribute.value)
      }
      ast::Expr::Subscript(subscript) => self.is_from_module(&subscript.value),
      ast::Expr::Call(call) => self.is_from_module(&call.func),
      _ => false,
    }
  }

  /// Whether storing to (or deleting) `target` sets something on such a module. An entry of
  /// `sys.modules` itself (`sys.modules[name] = ...`) is not.
  fn sets_on_module(&self, target: &ast::Expr) -> bool {
    match target {
      ast::Expr::Attribute(attribute) => self.is_from_module(&attribute.value),
      ast::Expr::Subscript(subscript) => {
        !is_sys_modules(&subscript.value) && self.is_from_module(&subscript.value)
      }
      ast::Expr::Tuple(tuple) => tuple.elts.iter().any(|element| self.sets_on_module(element)),
      ast::Expr::List(list) => list.elts.iter().any(|element| self.sets_on_module(element)),
      ast::Expr::Starred(starred) => self.sets_on_module(&starred.value),
      _ => false,
    }
  }
}

impl<'a> Visitor<'a> for SysModulesWrites {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    if !self.nested && matches!(stmt, ast::Stmt::FunctionDef(_)) {
      return;
    }
    let targets: Vec<&ast::Expr> = match stmt {
      ast::Stmt::Assign(assign) => assign.targets.iter().collect(),
      ast::Stmt::AugAssign(assign) => vec![&*assign.target],
      ast::Stmt::AnnAssign(assign) => vec![&*assign.target],
      ast::Stmt::Delete(delete) => delete.targets.iter().collect(),
      ast::Stmt::For(for_) => vec![&*for_.target],
      _ => Vec::new(),
    };
    if targets.into_iter().any(|target| self.sets_on_module(target)) {
      self.found = true;
    }
    if !self.found {
      visitor::walk_stmt(self, stmt);
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    if !self.nested && matches!(expr, ast::Expr::Lambda(_)) {
      return;
    }
    match expr {
      // `setattr(module, ...)`, `delattr(module, ...)`, `vars(module)`.
      ast::Expr::Call(call)
        if matches!(&*call.func, ast::Expr::Name(name)
          if matches!(name.id.as_str(), "setattr" | "delattr" | "vars"))
          && call.arguments.args.first().is_some_and(|object| self.is_from_module(object)) =>
      {
        self.found = true;
      }
      // `module.__dict__`, to be written through.
      ast::Expr::Attribute(attribute)
        if attribute.attr.as_str() == "__dict__" && self.is_from_module(&attribute.value) =>
      {
        self.found = true;
      }
      _ => {}
    }
    if !self.found {
      visitor::walk_expr(self, expr);
    }
  }
}

pub(crate) fn contains_yield(body: &[ast::Stmt]) -> bool {
  let mut finder = YieldFinder { found: false };
  for stmt in body {
    finder.visit_stmt(stmt);
  }
  finder.found
}

struct YieldFinder {
  found: bool,
}

impl<'a> Visitor<'a> for YieldFinder {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    if !matches!(stmt, ast::Stmt::FunctionDef(_) | ast::Stmt::ClassDef(_)) {
      visitor::walk_stmt(self, stmt);
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Yield(_) | ast::Expr::YieldFrom(_) => self.found = true,
      ast::Expr::Lambda(_) => {}
      _ => visitor::walk_expr(self, expr),
    }
  }
}

/// Names bound by `:=` anywhere inside `expr`, not counting lambdas (which have their own
/// scope). A `:=` inside a comprehension binds in the enclosing scope, so those count.
pub(crate) fn walrus_targets(expr: &ast::Expr) -> Vec<String> {
  let mut finder = WalrusFinder { names: Vec::new() };
  finder.visit_expr(expr);
  finder.names
}

struct WalrusFinder {
  names: Vec<String>,
}

impl<'a> Visitor<'a> for WalrusFinder {
  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Lambda(_) => return,
      ast::Expr::Named(named) => {
        if let ast::Expr::Name(name) = &*named.target
          && !self
            .names
            .iter()
            .any(|existing| existing == name.id.as_str())
        {
          self.names.push(name.id.as_str().to_string());
        }
      }
      _ => {}
    }
    visitor::walk_expr(self, expr);
  }
}

/// The names unmodelled code gets hold of, split by what it can do with the values.
#[derive(Default)]
pub(crate) struct Exposed {
  /// Names it reads other than to call them: it may change the objects they hold, and may keep
  /// them (or pass them on) for later.
  pub reads: Vec<String>,
  /// Names it only calls directly: if they are functions, they may run now.
  pub calls: Vec<String>,
  /// Names it reads when nothing in it is known to run code; see [`crate::Stmt::Unsupported`].
  pub operands: Vec<String>,
}

/// Names an unmodelled statement gets hold of, if it may run code that is not modelled. Empty
/// when the statement cannot run any (no call, function or class definition anywhere in it).
pub(crate) fn names_exposed_by_stmt(stmt: &ast::Stmt) -> Exposed {
  let mut finder = ReadFinder::default();
  finder.visit_stmt(stmt);
  // Besides running code, a statement can keep what it reads under another name. `assert` and
  // `del` cannot.
  let keeps = !matches!(stmt, ast::Stmt::Assert(_) | ast::Stmt::Delete(_));
  finder.exposed(keeps)
}

/// [`names_exposed_by_stmt`] for an unmodelled expression.
pub(crate) fn names_exposed_by_expr(expr: &ast::Expr) -> Exposed {
  let mut finder = ReadFinder::default();
  finder.visit_expr(expr);
  // The value of the expression may be, or contain, the objects it read (a slice of a list
  // holds the list's elements). A string or a comparison result cannot.
  let aliases = !matches!(
    expr,
    ast::Expr::FString(_) | ast::Expr::TString(_) | ast::Expr::Compare(_)
  );
  finder.exposed(aliases)
}

/// The names a lambda reads that are not its parameters.
pub(crate) fn outer_names_of_lambda(lambda: &ast::ExprLambda) -> Vec<String> {
  let mut reads = ReadFinder::scoped();
  reads.visit_expr(&lambda.body);
  let mut free = reads.names;
  for callee in reads.callees {
    if !free.contains(&callee) {
      free.push(callee);
    }
  }
  if let Some(parameters) = &lambda.parameters {
    let params: Vec<&str> = parameters
      .posonlyargs
      .iter()
      .chain(&parameters.args)
      .chain(&parameters.kwonlyargs)
      .map(|param| param.name().as_str())
      .chain(parameters.vararg.iter().map(|param| param.name.as_str()))
      .chain(parameters.kwarg.iter().map(|param| param.name.as_str()))
      .collect();
    free.retain(|name| !params.contains(&name.as_str()));
  }
  free
}

/// What a function body refers to outside itself: the names it reads that it does not bind
/// (its free names, including those of functions nested in it), and the names it, or a
/// function nested in it, declares `global` or `nonlocal` and so rebinds in another scope.
pub(crate) fn outer_names(def: &ast::StmtFunctionDef) -> (Vec<String>, Vec<String>) {
  let mut reads = ReadFinder::scoped();
  let mut local = Collector::default();
  let mut declared = DeclarationFinder {
    nested: true,
    ..DeclarationFinder::default()
  };
  for stmt in &def.body {
    reads.visit_stmt(stmt);
    local.visit_stmt(stmt);
    declared.visit_stmt(stmt);
  }
  let parameters = &def.parameters;
  let params = parameters
    .posonlyargs
    .iter()
    .chain(&parameters.args)
    .chain(&parameters.kwonlyargs)
    .map(|param| param.name().as_str())
    .chain(parameters.vararg.iter().map(|param| param.name.as_str()))
    .chain(parameters.kwarg.iter().map(|param| param.name.as_str()));
  for param in params {
    local.add(param);
  }

  let mut rebinds = declared.globals;
  rebinds.extend(declared.nonlocals);
  let mut free = reads.names;
  for callee in reads.callees {
    if !free.contains(&callee) {
      free.push(callee);
    }
  }
  free.retain(|name| !local.names.contains(name) || rebinds.contains(name));
  (free, rebinds)
}

/// The names local to `def` by Python's rules: its parameters and the names its body binds,
/// less those it declares `global` or `nonlocal`. Unlike [`bound_names`], this leaves out the
/// variables of comprehensions, which are their own scope (an assignment expression in one
/// still binds in the function), and does not look inside nested lambdas, functions or classes.
pub(crate) fn local_names(def: &ast::StmtFunctionDef, python2: bool) -> Vec<String> {
  let mut finder = LocalFinder {
    python2,
    ..LocalFinder::default()
  };
  for param in def.parameters.iter() {
    finder.add(param.name().as_str());
  }
  for stmt in &def.body {
    finder.visit_stmt(stmt);
  }
  let mut declared = DeclarationFinder::default();
  for stmt in &def.body {
    declared.visit_stmt(stmt);
  }
  finder
    .names
    .retain(|name| !declared.globals.contains(name) && !declared.nonlocals.contains(name));
  finder.names.sort_unstable();
  finder.names
}

/// The names a class body binds: looked up there, and then in the module, never in a
/// function around the class. Sorted.
/// The names a class body binds only by assigning a plain value: a name, an attribute of one, a
/// literal, or a tuple of those (`server_version = __sqlite_version__`). Such a value is what
/// was there already, not something the class statement made, so it is not a descriptor made
/// for the class (`cached_property(f)`, `Column(Text)`). Sorted.
pub(crate) fn plain_values(def: &ast::StmtClassDef) -> Vec<String> {
  fn plain(expr: &ast::Expr) -> bool {
    match expr {
      ast::Expr::Name(_)
      | ast::Expr::NumberLiteral(_)
      | ast::Expr::StringLiteral(_)
      | ast::Expr::BytesLiteral(_)
      | ast::Expr::BooleanLiteral(_)
      | ast::Expr::NoneLiteral(_)
      | ast::Expr::EllipsisLiteral(_) => true,
      ast::Expr::Attribute(attribute) => plain(&attribute.value),
      ast::Expr::Tuple(tuple) => tuple.elts.iter().all(plain),
      ast::Expr::UnaryOp(unary) => matches!(&*unary.operand, ast::Expr::NumberLiteral(_)),
      _ => false,
    }
  }
  fn walk(body: &[ast::Stmt], plain_names: &mut Vec<String>, other: &mut Vec<String>) {
    for stmt in body {
      match stmt {
        ast::Stmt::Assign(assign) if assign.targets.len() == 1 => match &assign.targets[0] {
          ast::Expr::Name(name) if plain(&assign.value) => {
            plain_names.push(name.id.as_str().to_string());
          }
          _ => other.extend(bound_names(stmt).0),
        },
        ast::Stmt::If(branch) => {
          walk(&branch.body, plain_names, other);
          for clause in &branch.elif_else_clauses {
            walk(&clause.body, plain_names, other);
          }
        }
        stmt => other.extend(bound_names(stmt).0),
      }
    }
  }
  let mut plain_names = Vec::new();
  let mut other = Vec::new();
  walk(&def.body, &mut plain_names, &mut other);
  plain_names.retain(|name| !other.contains(name));
  plain_names.sort_unstable();
  plain_names.dedup();
  plain_names
}

pub(crate) fn class_local_names(def: &ast::StmtClassDef, python2: bool) -> Vec<String> {
  let mut finder = LocalFinder {
    python2,
    ..LocalFinder::default()
  };
  for stmt in &def.body {
    finder.visit_stmt(stmt);
  }
  let mut declared = DeclarationFinder::default();
  for stmt in &def.body {
    declared.visit_stmt(stmt);
  }
  finder
    .names
    .retain(|name| !declared.globals.contains(name) && !declared.nonlocals.contains(name));
  finder.names.sort_unstable();
  finder.names
}

#[derive(Default)]
struct LocalFinder {
  names: Vec<String>,
  /// Inside a comprehension: only assignment expressions bind in the function.
  in_comprehension: bool,
  /// Python 2, where a list comprehension's variables are the scope's.
  python2: bool,
}

impl LocalFinder {
  fn add(&mut self, name: &str) {
    if !self.names.iter().any(|existing| existing == name) {
      self.names.push(name.to_string());
    }
  }
}

impl<'a> Visitor<'a> for LocalFinder {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      // The definition binds its name. Its decorators, defaults and bases are evaluated here,
      // but bind nothing that counts; its body is a scope of its own.
      ast::Stmt::FunctionDef(def) => self.add(def.name.as_str()),
      ast::Stmt::ClassDef(def) => self.add(def.name.as_str()),
      ast::Stmt::Import(import) => {
        for alias in &import.names {
          // `import a.b` binds `a`.
          let bound = alias.asname.as_ref().map_or_else(
            || alias.name.as_str().split('.').next().unwrap_or_default(),
            |asname| asname.as_str(),
          );
          self.add(bound);
        }
      }
      ast::Stmt::ImportFrom(import) => {
        for alias in &import.names {
          self.add(alias.asname.as_ref().unwrap_or(&alias.name).as_str());
        }
      }
      _ => visitor::walk_stmt(self, stmt),
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Name(name) if is_write(name.ctx) && !self.in_comprehension => {
        self.add(name.id.as_str());
      }
      // `(name := value)` binds in the function, even inside a comprehension.
      ast::Expr::Named(named) => {
        if let ast::Expr::Name(name) = &*named.target {
          self.add(name.id.as_str());
        }
        self.visit_expr(&named.value);
      }
      ast::Expr::Lambda(_) => {}
      ast::Expr::ListComp(_) if self.python2 && !self.in_comprehension => {
        visitor::walk_expr(self, expr);
      }
      ast::Expr::ListComp(_)
      | ast::Expr::SetComp(_)
      | ast::Expr::DictComp(_)
      | ast::Expr::Generator(_) => {
        let outer = std::mem::replace(&mut self.in_comprehension, true);
        visitor::walk_expr(self, expr);
        self.in_comprehension = outer;
      }
      _ => visitor::walk_expr(self, expr),
    }
  }

  fn visit_except_handler(&mut self, handler: &'a ast::ExceptHandler) {
    let ast::ExceptHandler::ExceptHandler(inner) = handler;
    if let Some(name) = &inner.name {
      self.add(name.as_str());
    }
    visitor::walk_except_handler(self, handler);
  }

  fn visit_pattern(&mut self, pattern: &'a ast::Pattern) {
    let name = match pattern {
      ast::Pattern::MatchAs(pattern) => pattern.name.as_ref(),
      ast::Pattern::MatchStar(pattern) => pattern.name.as_ref(),
      ast::Pattern::MatchMapping(pattern) => pattern.rest.as_ref(),
      _ => None,
    };
    if let Some(name) = name {
      self.add(name.as_str());
    }
    visitor::walk_pattern(self, pattern);
  }
}

#[derive(Default)]
struct DeclarationFinder {
  globals: Vec<String>,
  nonlocals: Vec<String>,
  /// Counting what nested functions and classes declare too: they may reach past this one.
  nested: bool,
}

impl<'a> Visitor<'a> for DeclarationFinder {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    let (declared, into) = match stmt {
      ast::Stmt::Global(global) => (&global.names, &mut self.globals),
      ast::Stmt::Nonlocal(nonlocal) => (&nonlocal.names, &mut self.nonlocals),
      // A nested function's declarations are its own, unless they are being counted.
      ast::Stmt::FunctionDef(_) | ast::Stmt::ClassDef(_) if !self.nested => return,
      _ => return visitor::walk_stmt(self, stmt),
    };
    for name in declared {
      if !into.iter().any(|existing| existing == name.as_str()) {
        into.push(name.as_str().to_string());
      }
    }
  }
}

#[derive(Default)]
struct ImportFinder {
  imports: Vec<crate::ModuleImport>,
}

impl<'a> Visitor<'a> for ImportFinder {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      ast::Stmt::Import(import) => {
        for alias in &import.names {
          self.imports.push(crate::ModuleImport {
            level: 0,
            module: Some(alias.name.as_str().to_string()),
            names: Vec::new(),
          });
        }
      }
      ast::Stmt::ImportFrom(import) => self.imports.push(crate::ModuleImport {
        level: import.level,
        module: import.module.as_ref().map(|m| m.as_str().to_string()),
        names: import
          .names
          .iter()
          .map(|alias| alias.name.as_str().to_string())
          .collect(),
      }),
      _ => visitor::walk_stmt(self, stmt),
    }
  }
}

/// Every import in `body`, at any depth.
pub(crate) fn imports(body: &[ast::Stmt]) -> Vec<crate::ModuleImport> {
  let mut finder = ImportFinder::default();
  for stmt in body {
    finder.visit_stmt(stmt);
  }
  finder.imports
}

#[derive(Default)]
struct CallFinder<'a> {
  callees: Vec<&'a ast::Expr>,
}

impl<'a> Visitor<'a> for CallFinder<'a> {
  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    if let ast::Expr::Call(call) = expr {
      self.callees.push(&call.func);
    }
    visitor::walk_expr(self, expr);
  }
}

/// What is called in the annotations of `def`'s parameters and return value.
pub(crate) fn annotation_callees(def: &ast::StmtFunctionDef) -> Vec<&ast::Expr> {
  let mut finder = CallFinder::default();
  let parameters = &def.parameters;
  let named = parameters
    .posonlyargs
    .iter()
    .chain(&parameters.args)
    .chain(&parameters.kwonlyargs)
    .filter_map(|param| param.annotation());
  let variadic = parameters
    .vararg
    .iter()
    .chain(&parameters.kwarg)
    .filter_map(|param| param.annotation.as_deref());
  for annotation in named.chain(variadic).chain(def.returns.as_deref()) {
    finder.visit_expr(annotation);
  }
  finder.callees
}

/// The names `stmt` declares `global` and `nonlocal`, anywhere inside it but not in nested
/// functions.
pub(crate) fn declarations(stmt: &ast::Stmt) -> (Vec<String>, Vec<String>) {
  let mut finder = DeclarationFinder::default();
  finder.visit_stmt(stmt);
  (finder.globals, finder.nonlocals)
}

#[derive(Default)]
struct ReadFinder {
  /// Names read anywhere but as the function of a call.
  names: Vec<String>,
  /// Names called directly.
  callees: Vec<String>,
  runs_code: bool,
  /// Finding free names: a function or lambda nested in what is searched counts only for
  /// its own free names, not for its parameters and the names it binds.
  scoped: bool,
}

impl ReadFinder {
  /// `keeps`: the syntax can hold on to what it reads even without running any code.
  fn exposed(self, keeps: bool) -> Exposed {
    if !self.runs_code && !keeps {
      return Exposed {
        operands: self.names,
        ..Exposed::default()
      };
    }
    let calls = self
      .callees
      .into_iter()
      .filter(|name| !self.names.contains(name))
      .collect();
    Exposed {
      reads: self.names,
      calls,
      operands: Vec::new(),
    }
  }
}

impl ReadFinder {
  fn scoped() -> Self {
    ReadFinder {
      scoped: true,
      ..ReadFinder::default()
    }
  }

  fn read(&mut self, name: &str) {
    if !self.names.iter().any(|existing| existing == name) {
      self.names.push(name.to_string());
    }
  }

  /// What is evaluated where a function or lambda is defined: decorators, defaults and
  /// annotations.
  fn visit_definition_site(&mut self, parameters: &'_ ast::Parameters) {
    for param in parameters
      .posonlyargs
      .iter()
      .chain(&parameters.args)
      .chain(&parameters.kwonlyargs)
    {
      if let Some(default) = &param.default {
        self.visit_expr(default);
      }
      if let Some(annotation) = &param.parameter.annotation {
        self.visit_expr(annotation);
      }
    }
  }
}

impl<'a> Visitor<'a> for ReadFinder {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    // A function defined here may be called later; what its body reads counts too.
    if matches!(stmt, ast::Stmt::FunctionDef(_) | ast::Stmt::ClassDef(_)) {
      self.runs_code = true;
    }
    if self.scoped
      && let ast::Stmt::FunctionDef(def) = stmt
    {
      for decorator in &def.decorator_list {
        self.visit_expr(&decorator.expression);
      }
      self.visit_definition_site(&def.parameters);
      if let Some(returns) = &def.returns {
        self.visit_expr(returns);
      }
      for name in outer_names(def).0 {
        self.read(&name);
      }
      return;
    }
    visitor::walk_stmt(self, stmt);
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Call(call) => {
        self.runs_code = true;
        if let ast::Expr::Name(name) = &*call.func {
          if !self
            .callees
            .iter()
            .any(|existing| existing == name.id.as_str())
          {
            self.callees.push(name.id.as_str().to_string());
          }
          // `super(C, self)`: `C` only says where in the resolution order to start looking. It
          // is not handed to anything.
          if name.id.as_str() == "super"
            && let [ast::Expr::Name(_), rest @ ..] = &*call.arguments.args
            && call.arguments.keywords.is_empty()
          {
            for arg in rest {
              self.visit_expr(arg);
            }
            return;
          }
          // The callee is accounted for; its arguments are ordinary reads.
          return self.visit_arguments(&call.arguments);
        }
        // `module.function(...)`: the name is read as usual, and what is called is noted
        // under its dotted name.
        if let ast::Expr::Attribute(attribute) = &*call.func
          && let ast::Expr::Name(name) = &*attribute.value
        {
          let dotted = format!("{}.{}", name.id.as_str(), attribute.attr.as_str());
          if !self.callees.contains(&dotted) {
            self.callees.push(dotted);
          }
        }
      }
      ast::Expr::Lambda(lambda) if self.scoped => {
        self.runs_code = true;
        if let Some(parameters) = &lambda.parameters {
          self.visit_definition_site(parameters);
        }
        for name in outer_names_of_lambda(lambda) {
          self.read(&name);
        }
        return;
      }
      ast::Expr::Lambda(_) | ast::Expr::Await(_) => self.runs_code = true,
      ast::Expr::Name(name)
        if name.ctx == ExprContext::Load
          && !self
            .names
            .iter()
            .any(|existing| existing == name.id.as_str()) =>
      {
        self.names.push(name.id.as_str().to_string());
      }
      _ => {}
    }
    visitor::walk_expr(self, expr);
  }
}

/// `a.b.c`, a name or one reached through others, as it is written.
fn dotted(expr: &ast::Expr) -> Option<String> {
  match expr {
    ast::Expr::Name(name) => Some(name.id.as_str().to_string()),
    ast::Expr::Attribute(attribute) => Some(format!("{}.{}", dotted(&attribute.value)?, attribute.attr.as_str())),
    _ => None,
  }
}

/// The names `test` being `truth` rules out being `None`: `x is not None`, `x` itself, and either
/// of an `and` that is true (or of an `or` that is false); when false, `x is None`.
fn names_not_none(test: &ast::Expr, truth: bool) -> Vec<String> {
  match test {
    ast::Expr::Name(name) if truth => vec![name.id.as_str().to_string()],
    ast::Expr::Compare(compare)
      if let [ast::Expr::Name(name), ast::Expr::NoneLiteral(_)] = &*compare.operands
        && let [op] = &*compare.ops
        && (*op == ast::CmpOp::IsNot) == truth
        && matches!(op, ast::CmpOp::Is | ast::CmpOp::IsNot) =>
    {
      vec![name.id.as_str().to_string()]
    }
    ast::Expr::BoolOp(bool_op) if (bool_op.op == ast::BoolOp::And) == truth => {
      bool_op.values.iter().flat_map(|value| names_not_none(value, truth)).collect()
    }
    ast::Expr::UnaryOp(unary) if unary.op == ast::UnaryOp::Not => names_not_none(&unary.operand, !truth),
    _ => Vec::new(),
  }
}

/// What the body of `def` does with attributes of its first parameter.
pub(crate) fn first_param_use(def: &ast::StmtFunctionDef) -> crate::FirstParamUse {
  struct Finder<'n> {
    name: &'n str,
    /// Names bound to an object of the class the parameter is, made here:
    /// `self = cls.__new__(cls)`.
    made: Vec<String>,
    found: crate::FirstParamUse,
    /// The names the function, or one nested in it, binds besides its parameters.
    bound: Vec<String>,
    /// Inside a `try` whose handlers catch `AttributeError`, or a `with` that is told of it.
    guarded: u32,
    /// Names the tests of the `if` statements around this point rule out being `None`.
    not_none: Vec<String>,
  }
  impl Finder<'_> {
    fn is_param(&self, expr: &ast::Expr) -> bool {
      matches!(expr, ast::Expr::Name(name) if name.id.as_str() == self.name)
    }

    /// `self.__dict__`.
    fn is_dict(&self, expr: &ast::Expr) -> bool {
      matches!(expr, ast::Expr::Attribute(attribute)
        if attribute.attr.as_str() == "__dict__" && self.is_param(&attribute.value))
    }
  }
  impl<'a> Visitor<'a> for Finder<'_> {
    fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
      // `self = cls.__new__(cls)`, `obj = cls(...)`, `obj = super().__new__(cls)`.
      if let ast::Stmt::Assign(assign) = stmt
        && let [ast::Expr::Name(target)] = assign.targets.as_slice()
        && let ast::Expr::Call(call) = &*assign.value
      {
        let makes = match &*call.func {
          callee if self.is_param(callee) => true,
          ast::Expr::Attribute(method) if method.attr.as_str() == "__new__" => call
            .arguments
            .args
            .first()
            .is_some_and(|first| self.is_param(first)),
          _ => false,
        };
        if makes {
          self.made.push(target.id.as_str().to_string());
        }
      }
      let given = match stmt {
        ast::Stmt::Assign(assign) => match &*assign.value {
          ast::Expr::Name(value) => {
            let name = value.id.as_str();
            let not_none = self.not_none.iter().any(|ruled_out| ruled_out == name);
            Some((assign, Given::Param(name.to_string(), not_none)))
          }
          ast::Expr::NoneLiteral(_) => Some((assign, Given::None)),
          ast::Expr::Call(call) => dotted(&call.func).map(|name| (assign, Given::Called(name))),
          _ => None,
        },
        _ => None,
      };
      if let ast::Stmt::AugAssign(assign) = stmt
        && let ast::Expr::Attribute(attribute) = &*assign.target
        && self.is_param(&attribute.value)
      {
        self.found.given.push((attribute.value.range().start(), Given::Updated));
      }
      if let Some((assign, value)) = given {
        for target in &assign.targets {
          if let ast::Expr::Attribute(attribute) = target
            && self.is_param(&attribute.value)
          {
            self.found.given.push((attribute.value.range().start(), value.clone()));
          }
        }
      }
      match stmt {
        // A nested function that takes a parameter of the same name means another object.
        ast::Stmt::FunctionDef(nested)
          if nested
            .parameters
            .iter()
            .any(|param| param.name().as_str() == self.name) => {}
        ast::Stmt::Try(try_stmt) => {
          let caught = try_stmt.handlers.iter().any(|handler| {
            let ast::ExceptHandler::ExceptHandler(handler) = handler;
            handler.type_.as_deref().is_none_or(catches_attribute_error)
          });
          self.guarded += u32::from(caught);
          self.visit_body(&try_stmt.body);
          self.guarded -= u32::from(caught);
          for handler in &try_stmt.handlers {
            self.visit_except_handler(handler);
          }
          self.visit_body(&try_stmt.orelse);
          self.visit_body(&try_stmt.finalbody);
        }
        // `with suppress(AttributeError):`, `with pytest.raises(AttributeError):`.
        ast::Stmt::With(with) => {
          for item in &with.items {
            self.visit_with_item(item);
          }
          let caught = with.items.iter().any(|item| {
            matches!(&item.context_expr, ast::Expr::Call(call)
              if call.arguments.args.iter().any(names_attribute_error))
          });
          self.guarded += u32::from(caught);
          self.visit_body(&with.body);
          self.guarded -= u32::from(caught);
        }
        // Where a test rules out `None` (`if x is not None:`, `if x:`), what the names it tests
        // hold there is not `None`; and in the `else` of `if x is None:`.
        ast::Stmt::If(if_stmt) => {
          self.visit_expr(&if_stmt.test);
          let before = self.not_none.len();
          self.not_none.extend(names_not_none(&if_stmt.test, true));
          self.visit_body(&if_stmt.body);
          self.not_none.truncate(before);
          let plain_else = matches!(if_stmt.elif_else_clauses.as_slice(), [clause] if clause.test.is_none());
          for clause in &if_stmt.elif_else_clauses {
            if let Some(test) = &clause.test {
              self.visit_expr(test);
            }
            if plain_else {
              self.not_none.extend(names_not_none(&if_stmt.test, false));
            }
            self.visit_body(&clause.body);
            self.not_none.truncate(before);
          }
        }
        // `self.x += 1` reads it before setting it (7.2.1).
        ast::Stmt::AugAssign(assign) => {
          if let ast::Expr::Attribute(target) = &*assign.target
            && self.is_param(&target.value)
            && self.guarded == 0
            && !(target.attr.starts_with("__") && target.attr.ends_with("__"))
          {
            let read = (target.attr.as_str().to_string(), target.attr.range());
            self.found.reads.push(read);
          }
          visitor::walk_stmt(self, stmt);
        }
        // `self.x: T` with no value only declares (7.2.2): nothing is stored, and the object is
        // only evaluated.
        ast::Stmt::AnnAssign(assign)
          if assign.value.is_none()
            && matches!(&*assign.target, ast::Expr::Attribute(attribute)
              if self.is_param(&attribute.value)) =>
        {
          self.visit_annotation(&assign.annotation);
        }
        _ => visitor::walk_stmt(self, stmt),
      }
    }

    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      if let ast::Expr::Name(name) = expr
        && name.ctx != ExprContext::Load
      {
        self.bound.push(name.id.as_str().to_string());
      }
      match expr {
        ast::Expr::Name(name) if name.id.as_str() == self.name && name.ctx != ExprContext::Load => {
          self.found.dynamic = true;
          self.found.rebound = true;
        }
        ast::Expr::Lambda(lambda)
          if lambda.parameters.as_ref().is_some_and(|params| {
            params
              .iter()
              .any(|param| param.name().as_str() == self.name)
          }) => {}
        // An attribute set on an object of the class made here.
        ast::Expr::Attribute(attribute)
          if attribute.ctx != ExprContext::Load
            && matches!(&*attribute.value, ast::Expr::Name(object)
              if self.made.iter().any(|made| made == object.id.as_str())) =>
        {
          self.found.stores.push(attribute.attr.as_str().to_string());
          visitor::walk_expr(self, expr);
        }
        ast::Expr::Attribute(attribute) if self.is_param(&attribute.value) => {
          let attr = attribute.attr.as_str();
          if attr == "__dict__" {
            // Read, it adds nothing; written through, below, it may add anything.
            if attribute.ctx != ExprContext::Load {
              self.found.dynamic = true;
            }
          } else if attribute.ctx != ExprContext::Load {
            self.found.stores.push(attr.to_string());
            self.found.sites.push((attr.to_string(), attribute.value.range().start()));
            if attribute.ctx == ExprContext::Store && self.guarded == 0 {
              self.found.assigned.push((attr.to_string(), attribute.attr.range()));
            }
          } else if self.guarded == 0 && !(attr.starts_with("__") && attr.ends_with("__")) {
            self
              .found
              .reads
              .push((attr.to_string(), attribute.attr.range()));
          }
        }
        // `self.__dict__[name] = value`, `self.__dict__.update(...)`.
        ast::Expr::Subscript(subscript)
          if subscript.ctx != ExprContext::Load && self.is_dict(&subscript.value) =>
        {
          self.found.dynamic = true;
          visitor::walk_expr(self, expr);
        }
        ast::Expr::Call(call)
          if matches!(&*call.func, ast::Expr::Attribute(method)
            if self.is_dict(&method.value)
              && matches!(method.attr.as_str(), "update" | "setdefault" | "__setitem__")) =>
        {
          self.found.dynamic = true;
          visitor::walk_expr(self, expr);
        }
        // `super().__setattr__("x", value)`, `object.__setattr__(self, "x", value)`.
        ast::Expr::Call(call)
          if matches!(&*call.func, ast::Expr::Attribute(method)
            if method.attr.as_str() == "__setattr__") =>
        {
          let ast::Expr::Attribute(method) = &*call.func else {
            unreachable!()
          };
          let through_super = matches!(&*method.value, ast::Expr::Call(inner)
            if matches!(&*inner.func, ast::Expr::Name(name) if name.id.as_str() == "super"));
          let args = &call.arguments.args;
          let name = if through_super {
            args.first()
          } else if args.first().is_some_and(|first| self.is_param(first)) {
            args.get(1)
          } else {
            None
          };
          match name {
            Some(ast::Expr::StringLiteral(name)) => {
              self.found.stores.push(name.value.to_str().to_string());
            }
            Some(_) => self.found.dynamic = true,
            None => {}
          }
          visitor::walk_expr(self, expr);
        }
        ast::Expr::Call(call) => {
          if let ast::Expr::Name(callee) = &*call.func
            && call
              .arguments
              .args
              .first()
              .is_some_and(|first| self.is_param(first))
          {
            match (callee.id.as_str(), call.arguments.args.get(1)) {
              ("setattr" | "delattr", Some(ast::Expr::StringLiteral(name))) => {
                self.found.stores.push(name.value.to_str().to_string());
              }
              ("setattr" | "delattr" | "vars", _) => self.found.dynamic = true,
              (callee, _) if self.guarded == 0 => self.found.first_given_to.push(callee.to_string()),
              _ => {}
            }
          }
          visitor::walk_expr(self, expr);
        }
        _ => visitor::walk_expr(self, expr),
      }
    }
  }
  /// `AttributeError` or a class it inherits from, written out, or a tuple with one.
  fn names_attribute_error(expr: &ast::Expr) -> bool {
    match expr {
      ast::Expr::Name(_) => catches_attribute_error(expr),
      ast::Expr::Tuple(tuple) => tuple.elts.iter().any(names_attribute_error),
      _ => false,
    }
  }
  fn catches_attribute_error(expr: &ast::Expr) -> bool {
    match expr {
      ast::Expr::Name(name) => matches!(
        name.id.as_str(),
        "AttributeError" | "Exception" | "BaseException"
      ),
      ast::Expr::Tuple(tuple) => tuple.elts.iter().any(catches_attribute_error),
      // A class of the project, or from outside it: it may be anything.
      _ => true,
    }
  }
  let Some(first) = def
    .parameters
    .posonlyargs
    .first()
    .or(def.parameters.args.first())
  else {
    let mut found = crate::FirstParamUse::default();
    if let Some(args) = &def.parameters.vararg {
      found.first_given_to = given_all(def, args.name.as_str());
    }
    return found;
  };
  let mut finder = Finder {
    name: first.parameter.name.as_str(),
    made: Vec::new(),
    found: crate::FirstParamUse::default(),
    bound: Vec::new(),
    guarded: 0,
    not_none: Vec::new(),
  };
  for stmt in &def.body {
    finder.visit_stmt(stmt);
  }
  let Finder { mut found, bound, made, .. } = finder;
  if !found.stores.is_empty() && !found.dynamic {
    found.read_first = read_first(def, first.parameter.name.as_str(), &found.stores);
  }
  found.makes = !made.is_empty();
  found.given.retain(|(_, value)| {
    let is_bound = |name: &str| bound.iter().any(|bound| bound == name);
    match value {
      Given::None | Given::Updated => true,
      Given::Param(name, _) => {
        let mut parameters = def.parameters.iter_non_variadic_params();
        !is_bound(name) && parameters.any(|param| param.name().as_str() == name)
      }
      Given::Called(name) => {
        let first = name.split('.').next().unwrap_or_default();
        !is_bound(first) && !def.parameters.iter().any(|param| param.name().as_str() == first)
      }
    }
  });
  found
}

/// Of `stores`, attributes the body of `def` sets on its parameter `name`, those it has certainly read
/// from it before it sets them, wherever it does (see [`crate::FirstParamUse::read_first`]).
fn read_first(def: &ast::StmtFunctionDef, name: &str, stores: &[String]) -> Vec<String> {
  use std::collections::BTreeSet;
  struct Order<'n> {
    name: &'n str,
    /// What has certainly been read by here; `None` where nothing gets here.
    read: Option<BTreeSet<String>>,
    /// What is set where it may not have been read.
    unread: BTreeSet<String>,
    /// Inside what may catch what a read raises: it goes on without having read.
    caught: u32,
  }
  impl Order<'_> {
    /// Goes through `part` as something that may not run, and comes back to before it.
    fn perhaps(&mut self, part: impl FnOnce(&mut Self)) -> Option<BTreeSet<String>> {
      let before = self.read.clone();
      part(self);
      std::mem::replace(&mut self.read, before)
    }

    /// Where any one of `ends` leads.
    fn join(&mut self, ends: Vec<Option<BTreeSet<String>>>) {
      self.read = ends
        .into_iter()
        .flatten()
        .reduce(|one, other| one.intersection(&other).cloned().collect());
    }

    fn body(&mut self, body: &[ast::Stmt]) {
      body.iter().for_each(|stmt| self.visit_stmt(stmt));
    }

    fn set(&mut self, attr: &str) {
      if self.read.as_ref().is_some_and(|read| !read.contains(attr)) {
        self.unread.insert(attr.to_string());
      }
    }
  }
  impl<'a> Visitor<'a> for Order<'_> {
    fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
      match stmt {
        // The value is worked out before it is put anywhere (7.2).
        ast::Stmt::Assign(assign) => {
          self.visit_expr(&assign.value);
          assign.targets.iter().for_each(|target| self.visit_expr(target));
        }
        ast::Stmt::AnnAssign(assign) => {
          if let Some(value) = &assign.value {
            self.visit_expr(value);
            self.visit_expr(&assign.target);
          }
        }
        // `self.x += 1` reads it, then the value, and then sets it (7.2.1).
        ast::Stmt::AugAssign(assign) => {
          if let ast::Expr::Attribute(target) = &*assign.target
            && matches!(&*target.value, ast::Expr::Name(object) if object.id.as_str() == self.name)
            && self.caught == 0
            && let Some(read) = &mut self.read
          {
            read.insert(target.attr.as_str().to_string());
          }
          self.visit_expr(&assign.value);
          self.visit_expr(&assign.target);
        }
        ast::Stmt::If(if_stmt) => {
          self.visit_expr(&if_stmt.test);
          let mut ends = vec![self.perhaps(|this| this.body(&if_stmt.body))];
          let mut has_else = false;
          for clause in &if_stmt.elif_else_clauses {
            match &clause.test {
              Some(test) => self.visit_expr(test),
              None => has_else = true,
            }
            ends.push(self.perhaps(|this| this.body(&clause.body)));
          }
          if !has_else {
            ends.push(self.read.clone());
          }
          self.join(ends);
        }
        ast::Stmt::While(while_stmt) => {
          self.visit_expr(&while_stmt.test);
          self.perhaps(|this| this.body(&while_stmt.body));
          self.perhaps(|this| this.body(&while_stmt.orelse));
        }
        ast::Stmt::For(for_stmt) => {
          self.visit_expr(&for_stmt.iter);
          self.perhaps(|this| {
            this.visit_expr(&for_stmt.target);
            this.body(&for_stmt.body);
          });
          self.perhaps(|this| this.body(&for_stmt.orelse));
        }
        // What is raised in it may be caught, or run what is in `finally` first.
        ast::Stmt::Try(try_stmt) => {
          self.caught += 1;
          self.perhaps(|this| {
            this.body(&try_stmt.body);
            this.body(&try_stmt.orelse);
          });
          self.caught -= 1;
          for handler in &try_stmt.handlers {
            let ast::ExceptHandler::ExceptHandler(handler) = handler;
            self.perhaps(|this| this.body(&handler.body));
          }
          self.body(&try_stmt.finalbody);
        }
        ast::Stmt::With(with) => {
          for item in &with.items {
            self.visit_expr(&item.context_expr);
            if let Some(target) = &item.optional_vars {
              self.visit_expr(target);
            }
          }
          self.caught += 1;
          self.perhaps(|this| this.body(&with.body));
          self.caught -= 1;
        }
        ast::Stmt::Match(match_stmt) => {
          self.visit_expr(&match_stmt.subject);
          for case in &match_stmt.cases {
            self.perhaps(|this| {
              visitor::walk_pattern(this, &case.pattern);
              if let Some(guard) = &case.guard {
                this.visit_expr(guard);
              }
              this.body(&case.body);
            });
          }
        }
        ast::Stmt::Return(_) | ast::Stmt::Raise(_) => {
          visitor::walk_stmt(self, stmt);
          self.read = None;
        }
        ast::Stmt::Break(_) | ast::Stmt::Continue(_) => self.read = None,
        // It runs when it is called, before or after any of this.
        ast::Stmt::FunctionDef(_) | ast::Stmt::ClassDef(_) => {
          let read = self.read.replace(BTreeSet::new());
          self.caught += 1;
          visitor::walk_stmt(self, stmt);
          self.caught -= 1;
          self.read = read;
        }
        ast::Stmt::Assert(assert) => self.visit_expr(&assert.test),
        // Nothing is read by it.
        ast::Stmt::Delete(_) => {}
        _ => visitor::walk_stmt(self, stmt),
      }
    }

    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      match expr {
        ast::Expr::Attribute(attribute)
          if matches!(&*attribute.value, ast::Expr::Name(object) if object.id.as_str() == self.name) =>
        {
          let attr = attribute.attr.as_str();
          if attribute.ctx != ExprContext::Load {
            self.set(attr);
          } else if self.caught == 0
            && let Some(read) = &mut self.read
          {
            read.insert(attr.to_string());
          }
        }
        ast::Expr::BoolOp(bool_op) => {
          if let [first, rest @ ..] = bool_op.values.as_slice() {
            self.visit_expr(first);
            self.perhaps(|this| rest.iter().for_each(|value| this.visit_expr(value)));
          }
        }
        ast::Expr::If(if_expr) => {
          self.visit_expr(&if_expr.test);
          self.perhaps(|this| this.visit_expr(&if_expr.body));
          self.perhaps(|this| this.visit_expr(&if_expr.orelse));
        }
        // `a < self.b < self.c` may stop at the first.
        ast::Expr::Compare(compare) if compare.comparators().len() > 1 => {
          let (always, perhaps) = compare.operands.split_at(2);
          always.iter().for_each(|value| self.visit_expr(value));
          self.perhaps(|this| perhaps.iter().for_each(|value| this.visit_expr(value)));
        }
        // Run later, or not at all, or for each of what may be nothing.
        ast::Expr::Lambda(_)
        | ast::Expr::ListComp(_)
        | ast::Expr::SetComp(_)
        | ast::Expr::DictComp(_)
        | ast::Expr::Generator(_) => {
          self.perhaps(|this| visitor::walk_expr(this, expr));
        }
        _ => visitor::walk_expr(self, expr),
      }
    }
  }
  let mut order = Order { name, read: Some(BTreeSet::new()), unread: BTreeSet::new(), caught: 0 };
  order.body(&def.body);
  // Set in a way not looked at there (`setattr(self, "x", value)`): there is one more of it than were
  // seen assigned.
  let mut assigned = Assigned { name, found: Vec::new() };
  def.body.iter().for_each(|stmt| assigned.visit_stmt(stmt));
  let times = |all: &[String], attr: &String| all.iter().filter(|other| *other == attr).count();
  stores
    .iter()
    .filter(|attr| !order.unread.contains(*attr) && times(stores, attr) == times(&assigned.found, attr))
    .cloned()
    .collect()
}

/// The attributes assigned or deleted on `name` where that is written out.
struct Assigned<'n> {
  name: &'n str,
  found: Vec<String>,
}

impl<'a> Visitor<'a> for Assigned<'_> {
  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    if let ast::Expr::Attribute(attribute) = expr
      && attribute.ctx != ExprContext::Load
      && matches!(&*attribute.value, ast::Expr::Name(object) if object.id.as_str() == self.name)
    {
      self.found.push(attribute.attr.as_str().to_string());
    }
    visitor::walk_expr(self, expr);
  }
}

/// The names the body of `def` calls with `*args` first, where it is only that: in a `return` or on
/// its own, not inside anything that may catch what the call raises.
fn given_all(def: &ast::StmtFunctionDef, args: &str) -> Vec<String> {
  fn among(body: &[ast::Stmt], args: &str, found: &mut Vec<String>) {
    for stmt in body {
      let value = match stmt {
        ast::Stmt::Return(returned) => returned.value.as_deref(),
        ast::Stmt::Assign(assign) => Some(&*assign.value),
        ast::Stmt::Expr(expr) => Some(&*expr.value),
        ast::Stmt::If(if_stmt) => {
          among(&if_stmt.body, args, found);
          for clause in &if_stmt.elif_else_clauses {
            among(&clause.body, args, found);
          }
          None
        }
        _ => None,
      };
      if let Some(ast::Expr::Call(call)) = value
        && let ast::Expr::Name(callee) = &*call.func
        && let Some(ast::Expr::Starred(first)) = call.arguments.args.first()
        && matches!(&*first.value, ast::Expr::Name(name) if name.id.as_str() == args)
      {
        found.push(callee.id.as_str().to_string());
      }
    }
  }
  let mut found = Vec::new();
  // `args = (other, *args)`: what comes first is another object.
  let assigns_args = def.body.iter().any(|stmt| bound_names(stmt).0.iter().any(|bound| bound == args));
  if !assigns_args {
    among(&def.body, args, &mut found);
  }
  found
}

/// Whether the body of `def` sets attributes on one of its parameters under names not written out:
/// see [`crate::FunctionDef::fills_a_param`].
pub(crate) fn fills_a_param(def: &ast::StmtFunctionDef) -> bool {
  let mut finder = Filled::default();
  def.body.iter().for_each(|stmt| finder.visit_stmt(stmt));
  finder.one_of(&def.parameters)
}

/// [`fills_a_param`], of a lambda.
pub(crate) fn lambda_fills_a_param(lambda: &ast::ExprLambda) -> bool {
  let mut finder = Filled::default();
  finder.visit_expr(&lambda.body);
  lambda.parameters.as_ref().is_some_and(|parameters| finder.one_of(parameters))
}

/// The names of what a body sets attributes on under names not written out, and those it binds.
/// Names that a function nested in it takes as parameters mean other objects there.
#[derive(Default)]
struct Filled {
  filled: Vec<String>,
  bound: Vec<String>,
  /// The parameters of the nested functions around this point.
  shadowed: Vec<String>,
}

impl Filled {
  fn one_of(&self, parameters: &ast::Parameters) -> bool {
    parameters.iter_non_variadic_params().any(|param| {
      let name = param.name().as_str();
      let among = |names: &[String]| names.iter().any(|each| each == name);
      among(&self.filled) && !among(&self.bound)
    })
  }

  /// `expr` is given an attribute under `name`.
  fn note(&mut self, expr: &ast::Expr, name: Option<&ast::Expr>) {
    if let ast::Expr::Name(target) = expr
      && !matches!(name, Some(ast::Expr::StringLiteral(_)))
      && !self.shadowed.iter().any(|name| name == target.id.as_str())
    {
      self.filled.push(target.id.as_str().to_string());
    }
  }

  /// `x`, of `x.__dict__`.
  fn of_dict(expr: &ast::Expr) -> Option<&ast::Expr> {
    match expr {
      ast::Expr::Attribute(attribute) if attribute.attr.as_str() == "__dict__" => Some(&attribute.value),
      _ => None,
    }
  }

  fn inside<'a>(&mut self, parameters: impl Iterator<Item = &'a ast::Identifier>, walk: impl FnOnce(&mut Self)) {
    let around = self.shadowed.len();
    self.shadowed.extend(parameters.map(|name| name.as_str().to_string()));
    walk(self);
    self.shadowed.truncate(around);
  }
}

impl<'a> Visitor<'a> for Filled {
  fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
    match stmt {
      ast::Stmt::FunctionDef(nested) => {
        let names = nested.parameters.iter().map(|param| param.name());
        self.inside(names, |this| visitor::walk_stmt(this, stmt));
      }
      _ => visitor::walk_stmt(self, stmt),
    }
  }

  fn visit_expr(&mut self, expr: &'a ast::Expr) {
    match expr {
      ast::Expr::Lambda(nested) => {
        let names = nested.parameters.iter().flat_map(|parameters| parameters.iter()).map(|param| param.name());
        self.inside(names, |this| visitor::walk_expr(this, expr));
        return;
      }
      ast::Expr::Name(name)
        if name.ctx != ExprContext::Load && !self.shadowed.iter().any(|shadowed| shadowed == name.id.as_str()) =>
      {
        self.bound.push(name.id.as_str().to_string());
      }
      // `x.__dict__ = values`, `x.__dict__[name] = value`.
      ast::Expr::Attribute(attribute) if attribute.ctx != ExprContext::Load => {
        if let Some(object) = Self::of_dict(expr) {
          self.note(object, None);
        }
      }
      ast::Expr::Subscript(subscript) if subscript.ctx != ExprContext::Load => {
        if let Some(object) = Self::of_dict(&subscript.value) {
          self.note(object, Some(&subscript.slice));
        }
      }
      ast::Expr::Call(call) => match (&*call.func, &*call.arguments.args) {
        (ast::Expr::Name(callee), [object, name, ..]) if callee.id.as_str() == "setattr" => {
          self.note(object, Some(name));
        }
        (ast::Expr::Name(callee), [object]) if callee.id.as_str() == "vars" => self.note(object, None),
        (ast::Expr::Attribute(method), args) => match (method.attr.as_str(), args) {
          // `object.__setattr__(x, name, value)`, `x.__setattr__(name, value)`.
          ("__setattr__", [object, name, _]) => self.note(object, Some(name)),
          ("__setattr__", [name, _]) => self.note(&method.value, Some(name)),
          ("update" | "setdefault" | "__setitem__", _) => {
            if let Some(object) = Self::of_dict(&method.value) {
              self.note(object, None);
            }
          }
          _ => {}
        },
        _ => {}
      },
      _ => {}
    }
    visitor::walk_expr(self, expr);
  }
}

/// The names a class body's `__slots__` lists: `Some(None)` if it has none, `None` if it has
/// one that is not a string or a tuple or list of strings.
/// Every string literal written in `body`, nested functions and classes included.
pub(crate) fn string_literals(body: &[ast::Stmt]) -> Vec<String> {
  #[derive(Default)]
  struct Finder {
    found: Vec<String>,
  }
  impl<'a> Visitor<'a> for Finder {
    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      if let ast::Expr::StringLiteral(string) = expr {
        let text = string.value.to_str();
        if !self.found.iter().any(|existing| existing == text) {
          self.found.push(text.to_string());
        }
      }
      visitor::walk_expr(self, expr);
    }
  }
  let mut finder = Finder::default();
  for stmt in body {
    finder.visit_stmt(stmt);
  }
  finder.found
}

pub(crate) fn slots(body: &[ast::Stmt]) -> Option<Option<Vec<String>>> {
  let mut found = None;
  for stmt in body {
    let ast::Stmt::Assign(assign) = stmt else {
      continue;
    };
    if !matches!(assign.targets.as_slice(), [ast::Expr::Name(name)] if name.id.as_str() == "__slots__")
    {
      continue;
    }
    let items: Vec<&ast::Expr> = match &*assign.value {
      ast::Expr::Tuple(tuple) => tuple.elts.iter().collect(),
      ast::Expr::List(list) => list.elts.iter().collect(),
      single @ ast::Expr::StringLiteral(_) => vec![single],
      _ => return None,
    };
    let mut names = Vec::new();
    for item in items {
      let ast::Expr::StringLiteral(name) = item else {
        return None;
      };
      names.push(name.value.to_str().to_string());
    }
    found = Some(names);
  }
  Some(found)
}

/// [`crate::Module::type_aliases`] of a module whose statements are `body`: the names given a type
/// expression at module level (in an `if` or `try` there too), where each module-level binding of
/// the name is such an assignment, with what the first one says. An assignment is read as one
/// only where its value is written as a type is: a union with `|`, a subscript of a name
/// (`Optional[X]`, `list[int]`), a string; a name alone is followed for what it holds instead.
pub(crate) fn type_aliases(body: &[ast::Stmt]) -> Vec<(String, crate::Annotation)> {
  fn operand(expr: &ast::Expr) -> bool {
    match expr {
      ast::Expr::Name(_) | ast::Expr::Attribute(_) | ast::Expr::NoneLiteral(_) | ast::Expr::StringLiteral(_) => true,
      ast::Expr::Subscript(subscript) => matches!(&*subscript.value, ast::Expr::Name(_) | ast::Expr::Attribute(_)),
      ast::Expr::BinOp(op) => op.op == ast::Operator::BitOr && operand(&op.left) && operand(&op.right),
      _ => false,
    }
  }
  fn written_as_type(expr: &ast::Expr) -> bool {
    match expr {
      ast::Expr::Subscript(_) | ast::Expr::BinOp(_) | ast::Expr::StringLiteral(_) => operand(expr),
      _ => false,
    }
  }
  fn says_type_alias(annotation: &ast::Expr) -> bool {
    match annotation {
      ast::Expr::Name(name) => name.id.as_str() == "TypeAlias",
      ast::Expr::Attribute(attribute) => attribute.attr.as_str() == "TypeAlias",
      _ => false,
    }
  }
  fn walk(stmts: &[ast::Stmt], found: &mut Vec<(String, crate::Annotation)>) {
    for stmt in stmts {
      match stmt {
        ast::Stmt::Assign(assign) => {
          if let [ast::Expr::Name(name)] = assign.targets.as_slice()
            && written_as_type(&assign.value)
          {
            found.push((name.id.to_string(), crate::Annotation::of(&assign.value)));
          }
        }
        ast::Stmt::AnnAssign(assign) => {
          if let ast::Expr::Name(name) = &*assign.target
            && let Some(value) = &assign.value
            && says_type_alias(&assign.annotation)
          {
            found.push((name.id.to_string(), crate::Annotation::of(value)));
          }
        }
        ast::Stmt::TypeAlias(alias) => {
          if let ast::Expr::Name(name) = &*alias.name {
            found.push((name.id.to_string(), crate::Annotation::of(&alias.value)));
          }
        }
        ast::Stmt::If(branch) => {
          walk(&branch.body, found);
          for clause in &branch.elif_else_clauses {
            walk(&clause.body, found);
          }
        }
        ast::Stmt::Try(try_stmt) => {
          walk(&try_stmt.body, found);
          for handler in &try_stmt.handlers {
            let ast::ExceptHandler::ExceptHandler(handler) = handler;
            walk(&handler.body, found);
          }
          walk(&try_stmt.orelse, found);
          walk(&try_stmt.finalbody, found);
        }
        _ => {}
      }
    }
  }
  let mut found = Vec::new();
  walk(body, &mut found);
  let mut bindings: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
  for stmt in body {
    for name in bound_names(stmt).0 {
      *bindings.entry(name).or_default() += 1;
    }
  }
  let mut aliases: Vec<(String, crate::Annotation)> = Vec::new();
  for (name, annotation) in &found {
    let defined = found.iter().filter(|(other, _)| other == name).count();
    if defined >= bindings.get(name).copied().unwrap_or(0) && !aliases.iter().any(|(known, _)| known == name) {
      aliases.push((name.clone(), annotation.clone()));
    }
  }
  aliases
}
