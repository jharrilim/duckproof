//! `sys.modules`: the modules imported so far, by name. What is declared of it here: the module
//! of the project a name written out gives is that module, `sys.modules[__name__]` the module
//! running. One read out by a name that is not known may be any module of the project, and one
//! read by a method of `sys.modules` is not followed: the objects each module it may be holds
//! are given up on, as for a module imported by a name not known. A name the program puts a
//! value of its own under is no longer known to give the module
//! (`sys.modules[__name__] = Wrapper()`).

use hir::{Expr, ExprId, Stmt};

use super::TyCheck;
use crate::ty::Ty;

/// Methods of `sys.modules` that give modules out of it: under one name, or all of them.
const GIVE_ONE: &[&str] = &["get", "pop", "setdefault", "__getitem__"];
const GIVE_ALL: &[&str] = &["values", "items", "copy", "popitem"];
/// Methods that put values of the program's own in it.
const PUT: &[&str] = &["update", "__setitem__", "setdefault"];

impl TyCheck<'_> {
  /// Whether `expr` is `sys.modules`, read from the module `sys` imported under its name.
  pub(in crate::infer) fn is_sys_modules(&self, expr: ExprId) -> bool {
    let Expr::Attribute { object, attr } = &self.module.exprs[expr] else {
      return false;
    };
    let Expr::Name(name) = &self.module.exprs[*object] else {
      return false;
    };
    attr == "modules"
      && match self.scope.lookup(name) {
        Some(Ty::Module(module)) => module == "sys",
        // Forgotten with the rest of the module's names (by `exec` in its namespace, say):
        // still `sys`, if nothing but `import sys` binds it.
        Some(Ty::External) => name == "sys" && self.only_imports_sys(),
        _ => false,
      }
  }

  /// Whether the module binds `sys` once, by `import sys` among its statements.
  fn only_imports_sys(&self) -> bool {
    !self.module.rebound_names.iter().any(|name| name == "sys")
      && self.module.body.iter().any(|stmt| {
        matches!(stmt, Stmt::Import(aliases)
          if aliases.iter().any(|alias| alias.name == "sys" && alias.asname.is_none()))
      })
  }

  /// The module of the project `key` names when used as a key of `sys.modules`: a name
  /// written out (or a string known), or `__name__` where the module does not bind it.
  fn module_keyed_by(&self, key: ExprId, ty: Option<&Ty>) -> Option<usize> {
    match (&self.module.exprs[key], ty) {
      (Expr::Name(name), _)
        if name == "__name__" && !self.module.bound_names.iter().any(|bound| bound == name) =>
      {
        Some(self.current)
      }
      (Expr::Str(name), _) => self.index.module(name),
      (_, Some(Ty::Str(Some(name)))) => self.index.module(name),
      _ => None,
    }
  }

  /// The name `key` is, used as a key of `sys.modules`, where it is known and names no module of
  /// the project.
  fn name_outside(&self, key: ExprId, ty: Option<&Ty>) -> Option<String> {
    let name = match (&self.module.exprs[key], ty) {
      (Expr::Str(name), _) => name.to_string(),
      (_, Some(Ty::Str(Some(name)))) => name.to_string(),
      _ => return None,
    };
    self.index.module(&name).is_none().then_some(name)
  }

  /// Whether `key`, used as a key of `sys.modules`, gives no module of the project: a name known
  /// that is none of theirs (the module cache holds each module under the name it was imported
  /// by, 5.3.1), where the program has put nothing of its own under it, or under a name not known.
  fn keyed_outside(&self, key: ExprId, ty: Option<&Ty>) -> bool {
    !self.modules_replaced.any
      && self
        .name_outside(key, ty)
        .is_some_and(|name| !self.modules_replaced.names.contains(&name))
  }

  /// `sys.modules[key]`, read: the module itself, when `key` names one of the project that is
  /// known to be there. Otherwise `None`, with what the module read may be handed on.
  pub(in crate::infer) fn module_out_of_sys(&mut self, key: ExprId, ty: &Ty) -> Option<Ty> {
    let Some(module) = self.module_keyed_by(key, Some(ty)) else {
      if !self.keyed_outside(key, Some(ty)) {
        self.all_modules_handed_on();
      }
      return None;
    };
    let name = self.index.name(module).to_string();
    if !self.modules_replaced.any
      && !self.modules_replaced.names.contains(&name)
      && self.index.module(&name) == Some(module)
    {
      return Some(Ty::Module(name.into()));
    }
    self.module_handed_on(module);
    None
  }

  /// `sys.modules[key] = value`: under that name, or under any if it is not known, what is
  /// read may be the program's own value rather than the module.
  pub(in crate::infer) fn module_put_in_sys(&mut self, key: Option<ExprId>, ty: Option<&Ty>) {
    match key.and_then(|key| self.module_keyed_by(key, ty)) {
      Some(module) => {
        let name = self.index.name(module).to_string();
        self.modules_replaced.names.push(name);
      }
      // Under a name known that is none of the project's: what is read under it may be what
      // was put there.
      None => match key.and_then(|key| self.name_outside(key, ty)) {
        Some(name) => self.modules_replaced.names.push(name),
        None => self.modules_replaced.any = true,
      },
    }
  }

  /// `sys.modules.method(args)`, before it is called as its stub says: what it may give out
  /// of `sys.modules` is handed on, and what it puts in is noted.
  pub(in crate::infer) fn sys_modules_method(&mut self, method: &str, args: &[ExprId]) {
    if PUT.contains(&method) {
      let key = args.first().copied().filter(|_| method != "update");
      self.module_put_in_sys(key, None);
    }
    if GIVE_ONE.contains(&method) {
      match args.first().and_then(|key| self.module_keyed_by(*key, None)) {
        Some(module) => self.module_handed_on(module),
        None if args.first().is_some_and(|key| self.keyed_outside(*key, None)) => {}
        None => self.all_modules_handed_on(),
      }
    } else if GIVE_ALL.contains(&method) {
      self.all_modules_handed_on();
    }
  }

  /// The module `module` may have been read out of `sys.modules`: see
  /// [`TyCheck::modules_handed_on`].
  fn module_handed_on(&mut self, module: usize) {
    // Where the file sets something on what it reads out this way, it is not seen.
    if self.sets_on_what_sys_modules_gives() {
      self.given_unseen.through_sys_modules.insert(module);
    }
    self.modules_handed_on(vec![module]);
  }

  /// Whether what the code running sets on what it reads out of `sys.modules` where the
  /// module read is not known may not be seen: the function running, or the module's own
  /// code, sets something on such a read (see `writes_through_sys_modules`).
  fn sets_on_what_sys_modules_gives(&self) -> bool {
    !self.scope.is_forgetting()
      && match self.fn_stack.last().and_then(|ctx| ctx.func) {
        Some(func) => self.def(func).writes_through_sys_modules,
        None => self.modules[self.current].names.writes_through_sys_modules,
      }
  }

  /// Any module of the project that has run, or is running, may have been read.
  fn all_modules_handed_on(&mut self) {
    // Where the file sets something on what it reads out this way, which module that is
    // is not seen: any may have been given names. Only read, each keeps its names, as for
    // `importlib.import_module` under a name not known.
    if self.sets_on_what_sys_modules_gives() {
      self.given_unseen.all_through_sys_modules = true;
    }
    let modules = (0..self.index.paths.len())
      .filter(|module| *module == self.current || self.scope.has_run(*module))
      .collect();
    self.modules_handed_on(modules);
  }

  /// Each of `modules` may have been read out of `sys.modules` where what is done with it is
  /// not followed: the objects each holds are given up on. What their names are bound to is
  /// kept, as for a module imported by a name not known (see `importlib.rs`): a module read
  /// this way is read from far more often than its names are bound through it.
  pub(in crate::infer) fn modules_handed_on(&mut self, modules: Vec<usize>) {
    let mut held = Vec::new();
    let mut bare = Vec::new();
    for module in modules {
      self.scope.module_objects(module, &mut held, &mut bare);
    }
    for function in bare {
      self.functions[function].attrs_lost = true;
    }
    crate::heap::giving_up_for("held by a module that may have been read out of `sys.modules`", || {
      crate::heap::giving_up_unless_said("handed to code that is not followed", || {
        self.escape_all(&held)
      })
    });
  }
}

/// The names of `sys.modules` the program has put values of its own under.
#[derive(Default)]
pub(in crate::infer) struct ModulesReplaced {
  names: Vec<String>,
  /// Under a name that is not known.
  any: bool,
}
