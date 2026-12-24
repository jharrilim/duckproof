//! What the body of a function does with attributes of its first parameter, which in a method is the
//! object: those it reads, sets and reads before it sets them.

use super::*;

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

/// Walks a function's body for what it does with its first parameter.
struct Finder<'n> {
  name: &'n str,
  /// Names bound to an object of the class the parameter is, made here:
  /// `self = cls.__new__(cls)`.
  made: Vec<String>,
  /// How many tests are being gone through.
  testing: u32,
  /// Those of them made by calling the parameter, and what is read from them.
  called: Vec<String>,
  called_reads: Vec<(String, String, diagnostics::TextRange)>,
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

  fn visit_test(&mut self, test: &ast::Expr) {
    self.testing += 1;
    self.visit_expr(test);
    self.testing -= 1;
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
      if self.is_param(&call.func) {
        self.called.push(target.id.as_str().to_string());
      }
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
        self.visit_test(&if_stmt.test);
        let before = self.not_none.len();
        self.not_none.extend(names_not_none(&if_stmt.test, true));
        self.visit_body(&if_stmt.body);
        self.not_none.truncate(before);
        let plain_else = matches!(if_stmt.elif_else_clauses.as_slice(), [clause] if clause.test.is_none());
        for clause in &if_stmt.elif_else_clauses {
          if let Some(test) = &clause.test {
            self.visit_test(test);
          }
          if plain_else {
            self.not_none.extend(names_not_none(&if_stmt.test, false));
          }
          self.visit_body(&clause.body);
          self.not_none.truncate(before);
        }
      }
      ast::Stmt::While(while_stmt) => {
        self.visit_test(&while_stmt.test);
        self.visit_body(&while_stmt.body);
        self.visit_body(&while_stmt.orelse);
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
      ast::Expr::If(either) => {
        self.visit_test(&either.test);
        self.visit_expr(&either.body);
        self.visit_expr(&either.orelse);
      }
      ast::Expr::Attribute(attribute) if self.is_param(&attribute.value) => {
        let attr = attribute.attr.as_str();
        if self.testing > 0 {
          self.found.tested.push(attr.to_string());
        }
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
      ast::Expr::Attribute(attribute)
        if attribute.ctx == ExprContext::Load
          && let ast::Expr::Name(object) = &*attribute.value
          && self.called.iter().any(|made| made == object.id.as_str()) =>
      {
        let attr = attribute.attr.as_str();
        if self.guarded == 0 && !(attr.starts_with("__") && attr.ends_with("__")) {
          self.called_reads.push((
            object.id.as_str().to_string(),
            attr.to_string(),
            attribute.attr.range(),
          ));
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

/// Whether a function or class within `body` binds `name` for itself, or a statement does other than by
/// writing it as a name (`import name`, `except E as name`, `def name`).
fn nested_binds(body: &[ast::Stmt], name: &str) -> bool {
  struct Binds<'n>(&'n str, bool);
  impl<'a> Visitor<'a> for Binds<'_> {
    fn visit_stmt(&mut self, stmt: &'a ast::Stmt) {
      let named = match stmt {
        ast::Stmt::FunctionDef(def) => {
          def.name.as_str() == self.0
            || def
              .parameters
              .iter()
              .any(|param| param.name().as_str() == self.0)
        }
        ast::Stmt::ClassDef(class) => class.name.as_str() == self.0,
        ast::Stmt::Import(_) | ast::Stmt::ImportFrom(_) => {
          bound_names(stmt).0.iter().any(|bound| bound == self.0)
        }
        ast::Stmt::Global(global) => global.names.iter().any(|bound| bound.as_str() == self.0),
        _ => false,
      };
      self.1 |= named;
      visitor::walk_stmt(self, stmt);
    }

    fn visit_pattern(&mut self, pattern: &'a ast::Pattern) {
      let named = match pattern {
        ast::Pattern::MatchAs(pattern) => &pattern.name,
        ast::Pattern::MatchStar(pattern) => &pattern.name,
        ast::Pattern::MatchMapping(pattern) => &pattern.rest,
        _ => &None,
      };
      self.1 |= named.as_ref().is_some_and(|bound| bound.as_str() == self.0);
      visitor::walk_pattern(self, pattern);
    }

    fn visit_except_handler(&mut self, handler: &'a ast::ExceptHandler) {
      let ast::ExceptHandler::ExceptHandler(caught) = handler;
      self.1 |= caught
        .name
        .as_ref()
        .is_some_and(|bound| bound.as_str() == self.0);
      visitor::walk_except_handler(self, handler);
    }

    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      if let ast::Expr::Lambda(lambda) = expr {
        let params = lambda.parameters.as_ref();
        self.1 |=
          params.is_some_and(|params| params.iter().any(|param| param.name().as_str() == self.0));
      }
      visitor::walk_expr(self, expr);
    }
  }
  let mut binds = Binds(name, false);
  body.iter().for_each(|stmt| binds.visit_stmt(stmt));
  binds.1
}

/// `AttributeError` or a class it inherits from, written out, or a tuple with one.
fn names_attribute_error(expr: &ast::Expr) -> bool {
  match expr {
    ast::Expr::Name(_) => catches_attribute_error(expr),
    ast::Expr::Tuple(tuple) => tuple.elts.iter().any(names_attribute_error),
    _ => false,
  }
}

/// Whether `except` with this catches an `AttributeError`, or may.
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

/// What the body of `def` does with attributes of its first parameter.
pub(crate) fn first_param_use(def: &ast::StmtFunctionDef) -> crate::FirstParamUse {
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
    testing: 0,
    called: Vec::new(),
    called_reads: Vec::new(),
    found: crate::FirstParamUse::default(),
    bound: Vec::new(),
    guarded: 0,
    not_none: Vec::new(),
  };
  for stmt in &def.body {
    finder.visit_stmt(stmt);
  }
  let Finder {
    mut found,
    bound,
    made,
    called_reads,
    ..
  } = finder;
  let rebound = found.rebound;
  // What is done to the name from there on is done to another object. A static method is not called with
  // the object: it may name what it is given as it likes.
  let is_static = |decorator: &ast::Decorator| {
    matches!(&decorator.expression, ast::Expr::Name(name) if name.id.as_str() == "staticmethod")
  };
  found.dynamic |= rebound && !def.decorator_list.iter().any(is_static);
  // Bound to that and nothing else, by this function and those nested in it.
  let once = |name: &String| {
    bound.iter().filter(|bound| *bound == name).count() == 1
      && !nested_binds(&def.body, name)
      && !def
        .parameters
        .iter()
        .any(|param| param.name().as_str() == name)
  };
  let of_made = called_reads
    .into_iter()
    .filter(|(object, ..)| !rebound && once(object));
  found.made_reads = of_made.map(|(_, attr, range)| (attr, range)).collect();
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
