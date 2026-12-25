//! The `__init__` that `@dataclass` makes for a class, written out as the definition Python
//! would run, so that it is checked and followed as any other. Which decorator is
//! `dataclasses.dataclass` is known only once names are: the checker uses what is made here
//! only for a class whose decorator turns out to be it.

use diagnostics::{Ranged, TextRange};
use ruff_python_ast::{self as ast, name::Name};

/// What `@dataclass`, if a decorator of the class is written as it, makes of the class.
pub(crate) struct Made<'a> {
  /// The `__init__` it makes; none with `init=False`, or for a class that defines its own.
  pub(crate) init: Option<ast::StmtFunctionDef>,
  /// The class attributes it replaces: each field declared with `field(...)` becomes its
  /// default, or is taken away when it has none.
  pub(crate) class_values: Vec<(&'a str, Option<&'a ast::Expr>)>,
  /// See [`crate::Dataclass::match_args`].
  pub(crate) match_args: Option<Vec<String>>,
}

/// What a field's `__init__` gives it when it is not passed.
enum Unpassed<'a> {
  /// Nothing: it has to be passed.
  Required,
  /// This value.
  Value(&'a ast::Expr),
  /// What calling this gives (`field(default_factory=list)`); `call` is the whole `field(...)`.
  Factory { factory: &'a ast::Expr, call: &'a ast::Expr },
}

/// One field the class body declares (`name: T` or `name: T = default`).
struct Field<'a> {
  name: &'a str,
  /// The statement that declares it, and the name in it.
  statement: TextRange,
  target: TextRange,
  default: Unpassed<'a>,
  /// `__init__` takes it (not `field(init=False)`).
  init: bool,
  kw_only: bool,
  /// `InitVar[T]`: passed to `__init__` and on to `__post_init__`, not kept.
  init_var: bool,
  /// Declared with `field(...)`.
  by_field: bool,
}

/// What `@dataclass` makes of class `def`; `None` if no decorator is written as `dataclass`, or
/// one asks for what is not modelled (`order=True`, `slots=True`, a keyword whose value is not
/// written out), or a field is declared in a way not modelled.
pub(crate) fn made(def: &ast::StmtClassDef) -> Option<Made<'_>> {
  let options = def
    .decorator_list
    .iter()
    .find_map(|decorator| options(&decorator.expression))??;
  let flag = |name: &str, default: bool| -> Option<bool> {
    match options.iter().find(|(key, _)| *key == name) {
      None => Some(default),
      Some((_, Some(value))) => Some(*value),
      Some((_, None)) => None,
    }
  };
  let (Some(init), Some(kw_only), Some(false), Some(false), Some(match_args)) = (
    flag("init", true),
    flag("kw_only", false),
    flag("order", false),
    flag("slots", false),
    flag("match_args", true),
  ) else {
    return None;
  };
  let defines = |name: &str| {
    def.body.iter().any(
      |stmt| matches!(stmt, ast::Stmt::FunctionDef(function) if function.name.as_str() == name),
    )
  };
  let fields = fields(&def.body, kw_only)?;
  let class_values = fields
    .iter()
    .filter(|field| field.by_field)
    .map(|field| match field.default {
      Unpassed::Value(value) => (field.name, Some(value)),
      _ => (field.name, None),
    })
    .collect();
  let init = (init && !defines("__init__")).then(|| init_def(def, &fields, defines("__post_init__")));
  let sets_its_own = def
    .body
    .iter()
    .any(|stmt| crate::binds::bound_names(stmt).0.iter().any(|name| name == "__match_args__"));
  let match_args = (match_args && !sets_its_own).then(|| {
    let by_position = fields.iter().filter(|field| field.init && !field.kw_only);
    by_position.map(|field| field.name.to_string()).collect()
  });
  Some(Made { init, class_values, match_args })
}

/// Keywords, each with its value when it is `True` or `False`.
type Keywords<'a> = Vec<(&'a str, Option<bool>)>;

/// The keywords a decorator written as `dataclass` or `dataclass(...)` is given, each with its
/// value when it is `True` or `False`; `None` for a decorator that is not one, and `Some(None)`
/// for one given something else (positional arguments, `**options`).
#[allow(clippy::option_option)]
fn options(decorator: &ast::Expr) -> Option<Option<Keywords<'_>>> {
  let named = |expr: &ast::Expr| match expr {
    ast::Expr::Name(name) => name.id.as_str() == "dataclass",
    ast::Expr::Attribute(attribute) => attribute.attr.as_str() == "dataclass",
    _ => false,
  };
  match decorator {
    expr if named(expr) => Some(Some(Vec::new())),
    ast::Expr::Call(call) if named(&call.func) => {
      if !call.arguments.args.is_empty() {
        return Some(None);
      }
      let mut options = Vec::new();
      for keyword in &call.arguments.keywords {
        let Some(name) = &keyword.arg else {
          return Some(None);
        };
        let value = match &keyword.value {
          ast::Expr::BooleanLiteral(value) => Some(value.value),
          _ => None,
        };
        options.push((name.as_str(), value));
      }
      Some(Some(options))
    }
    _ => None,
  }
}

/// The last name an annotation is written with (`ClassVar` of `typing.ClassVar[int]`), or of
/// one written as a string, the text before any `[`.
fn annotation_name(annotation: &ast::Expr) -> Option<String> {
  match annotation {
    ast::Expr::Name(name) => Some(name.id.as_str().to_string()),
    ast::Expr::Attribute(attribute) => Some(attribute.attr.as_str().to_string()),
    ast::Expr::Subscript(subscript) => annotation_name(&subscript.value),
    ast::Expr::StringLiteral(text) => {
      let text = text.value.to_str();
      let head = text.split('[').next().unwrap_or_default().trim();
      Some(head.rsplit('.').next().unwrap_or(head).to_string())
    }
    _ => None,
  }
}

/// The fields the class body declares, in order; `None` if one is declared in a way not
/// modelled (`field(...)` given something besides keywords written out).
fn fields(body: &[ast::Stmt], kw_only: bool) -> Option<Vec<Field<'_>>> {
  let mut fields = Vec::new();
  let mut kw_only = kw_only;
  for stmt in body {
    let ast::Stmt::AnnAssign(declared) = stmt else {
      continue;
    };
    let ast::Expr::Name(target) = &*declared.target else {
      continue;
    };
    let kind = annotation_name(&declared.annotation);
    match kind.as_deref() {
      Some("ClassVar") => continue,
      // `_: KW_ONLY`: the fields after it are passed by name.
      Some("KW_ONLY") => {
        kw_only = true;
        continue;
      }
      _ => {}
    }
    let mut field = Field {
      name: target.id.as_str(),
      statement: declared.range(),
      target: target.range(),
      default: Unpassed::Required,
      init: true,
      kw_only,
      init_var: kind.as_deref() == Some("InitVar"),
      by_field: false,
    };
    match declared.value.as_deref() {
      None => {}
      Some(ast::Expr::Call(call))
        if matches!(&*call.func, ast::Expr::Name(name) if name.id.as_str() == "field")
          || matches!(&*call.func, ast::Expr::Attribute(attribute) if attribute.attr.as_str() == "field") =>
      {
        if !call.arguments.args.is_empty() {
          return None;
        }
        field.by_field = true;
        for keyword in &call.arguments.keywords {
          let flag = match &keyword.value {
            ast::Expr::BooleanLiteral(value) => Some(value.value),
            _ => None,
          };
          match keyword.arg.as_ref().map(ast::Identifier::as_str) {
            Some("default") => field.default = Unpassed::Value(&keyword.value),
            Some("default_factory") => {
              field.default = Unpassed::Factory {
                factory: &keyword.value,
                call: declared.value.as_deref()?,
              };
            }
            Some("init") => field.init = flag?,
            Some("kw_only") => field.kw_only = flag?,
            Some(_) => {}
            None => return None,
          }
        }
      }
      Some(value) => field.default = Unpassed::Value(value),
    }
    fields.push(field);
  }
  Some(fields)
}

fn name_expr(name: &str, range: TextRange, ctx: ast::ExprContext) -> ast::Expr {
  ast::Expr::Name(ast::ExprName {
    node_index: ast::AtomicNodeIndex::default(),
    range,
    id: Name::new(name),
    ctx,
  })
}

/// `self.name`, read or assigned.
fn self_attribute(name: &str, range: TextRange, ctx: ast::ExprContext) -> ast::Expr {
  ast::Expr::Attribute(ast::ExprAttribute {
    node_index: ast::AtomicNodeIndex::default(),
    range,
    value: Box::new(name_expr("self", range, ast::ExprContext::Load)),
    attr: ast::Identifier::new(name, range),
    ctx,
  })
}

/// `callee(args...)`, all at `range`.
fn call(callee: ast::Expr, args: Vec<ast::Expr>, range: TextRange) -> ast::Expr {
  ast::Expr::Call(ast::ExprCall {
    node_index: ast::AtomicNodeIndex::default(),
    range_start: range.start(),
    func: Box::new(callee),
    arguments: ast::Arguments {
      range,
      node_index: ast::AtomicNodeIndex::default(),
      args: args.into_iter().collect(),
      keywords: Default::default(),
    },
  })
}

fn parameter(name: &str, range: TextRange, default: Option<ast::Expr>) -> ast::ParameterWithDefault {
  ast::ParameterWithDefault {
    range,
    node_index: ast::AtomicNodeIndex::default(),
    parameter: ast::Parameter {
      range,
      node_index: ast::AtomicNodeIndex::default(),
      name: ast::Identifier::new(name, range),
      annotation: None,
    },
    default: default.map(Box::new),
  }
}

/// `def __init__(self, <fields>, *, <keyword-only fields>)`, which keeps what it is given
/// under each field's name (and each field it does not take, its default), then calls
/// `self.__post_init__` with the `InitVar`s if the class defines it. It is said to be where
/// the class's name is; what it does with a field, where the field is declared.
fn init_def(def: &ast::StmtClassDef, fields: &[Field<'_>], post_init: bool) -> ast::StmtFunctionDef {
  let at = def.name.range();
  let mut args = vec![parameter("self", at, None)];
  let mut kwonlyargs = Vec::new();
  let mut body = Vec::new();
  for field in fields {
    if field.init {
      let default = match &field.default {
        Unpassed::Required => None,
        Unpassed::Value(value) => Some((*value).clone()),
        // Not a value written out: what the parameter has when not passed is not known.
        Unpassed::Factory { call, .. } => Some((*call).clone()),
      };
      let param = parameter(field.name, field.target, default);
      if field.kw_only {
        kwonlyargs.push(param);
      } else {
        args.push(param);
      }
    }
    if field.init_var {
      continue;
    }
    let value = match (&field.default, field.init) {
      (_, true) => name_expr(field.name, field.target, ast::ExprContext::Load),
      (Unpassed::Value(value), false) => (*value).clone(),
      (Unpassed::Factory { factory, .. }, false) => call((*factory).clone(), Vec::new(), field.target),
      (Unpassed::Required, false) => continue,
    };
    body.push(ast::Stmt::Assign(ast::StmtAssign {
      node_index: ast::AtomicNodeIndex::default(),
      range: field.statement,
      targets: vec![self_attribute(field.name, field.target, ast::ExprContext::Store)],
      value: Box::new(value),
    }));
  }
  if post_init {
    let init_vars = fields
      .iter()
      .filter(|field| field.init_var)
      .map(|field| name_expr(field.name, field.target, ast::ExprContext::Load))
      .collect();
    body.push(ast::Stmt::Expr(ast::StmtExpr {
      node_index: ast::AtomicNodeIndex::default(),
      range: at,
      value: Box::new(call(
        self_attribute("__post_init__", at, ast::ExprContext::Load),
        init_vars,
        at,
      )),
    }));
  }
  if body.is_empty() {
    body.push(ast::Stmt::Pass(ast::StmtPass {
      node_index: ast::AtomicNodeIndex::default(),
      range: at,
    }));
  }
  ast::StmtFunctionDef {
    node_index: ast::AtomicNodeIndex::default(),
    range: at,
    is_async: false,
    decorator_list: Default::default(),
    name: ast::Identifier::new("__init__", at),
    type_params: None,
    parameters: Box::new(ast::Parameters {
      range: at,
      node_index: ast::AtomicNodeIndex::default(),
      posonlyargs: Default::default(),
      args: args.into_iter().collect(),
      vararg: None,
      kwonlyargs: kwonlyargs.into_iter().collect(),
      kwarg: None,
    }),
    returns: None,
    body: body.into_iter().collect(),
  }
}
