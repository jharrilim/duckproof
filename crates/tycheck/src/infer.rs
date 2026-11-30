//! Type inference. Like duckstruct's, it doubles as a partial evaluator: literals keep their
//! values, operators fold, a condition with a known value selects its branch, and a call
//! re-evaluates the callee's body with the argument types so the result is as precise as the
//! inputs.

mod call;
mod collections;
mod flow;
mod imports;
mod ops;

use diagnostics::{Diagnostic, DiagnosticBundle, TextRange};
use hir::{AssignTarget, BoolOp, Expr, ExprId, FunctionDef, Module, ParamKind, Stmt};
use indexmap::IndexMap;
use la_arena::ArenaMap;

use crate::project::ProjectIndex;
use crate::scope::{Declared, Frame, Scope};
use crate::signature::{Signature, SignatureParam};
use crate::ty::{ObjectKind, Ty};

/// A function definition as inferred during one run of the body it is in.
pub(crate) struct FuncInfo<'m> {
  pub def: &'m FunctionDef,
  /// The module it is defined in.
  pub module: usize,
  /// Defined at module level rather than inside a function.
  pub home_is_module: bool,
  /// Activation of the function (or module) body that was running when it was defined.
  pub home: u32,
  /// The enclosing function frames as that run left them, for calls made after it ended.
  pub captured: Option<Vec<Frame>>,
  /// Variables outside the function that inferring its body changed: rebound, or holding an
  /// object the body changes.
  pub effects: Vec<String>,
  /// Code we do not evaluate holds it and may call it at any time.
  pub released: bool,
  /// The class it is a method of, if it is defined directly in a class body.
  pub class: Option<usize>,
}

pub(crate) struct ClassInfo {
  /// Class-level attributes and methods.
  pub attrs: IndexMap<String, Ty>,
  pub mro: Vec<usize>,
  /// Inherits from something that is not a class of the project (a framework class, say), so
  /// it may have attributes we cannot see.
  pub opaque: bool,
}

/// `__name__`-style attributes, many of which every object has (`__dict__`, `__class__`,
/// `__doc__`) without its class defining them.
fn is_dunder(attr: &str) -> bool {
  attr.len() > 4 && attr.starts_with("__") && attr.ends_with("__")
}

/// Python's C3 linearization: the order in which class `id` and its ancestors are searched for
/// an attribute. `None` if the bases cannot be ordered consistently.
fn linearize(id: usize, bases: &[usize], classes: &[ClassInfo]) -> Option<Vec<usize>> {
  let mut sequences: Vec<Vec<usize>> = bases
    .iter()
    .map(|base| classes[*base].mro.clone())
    .collect();
  sequences.push(bases.to_vec());
  let mut order = vec![id];
  loop {
    sequences.retain(|sequence| !sequence.is_empty());
    if sequences.is_empty() {
      return Some(order);
    }
    // The next class is the head of some sequence that no other sequence has further down.
    let next = sequences
      .iter()
      .map(|sequence| sequence[0])
      .find(|candidate| {
        sequences
          .iter()
          .all(|sequence| !sequence[1..].contains(candidate))
      })?;
    order.push(next);
    for sequence in &mut sequences {
      sequence.retain(|class| *class != next);
    }
  }
}

/// Whether control continues past a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
  Next,
  /// Left through `return`, `raise`, `break` or `continue`.
  Exit,
}

/// What the function being inferred has done across all of its paths so far.
#[derive(Default)]
struct FnCtx {
  /// Parameters whose constraints are being collected (empty when evaluating a call).
  params: Vec<String>,
  /// Join of the types returned so far.
  ret: Option<Ty>,
  /// Join, over the paths that returned so far, of the constraint each placed on each parameter.
  /// A parameter is only required to provide what every returning path used.
  constraints: Option<Vec<Ty>>,
  /// An unmodelled statement was seen; it may return or bind anything.
  saw_unsupported: bool,
  /// Join of the function's own frame at each point it returned: its local state on exit.
  exit_frame: Option<Frame>,
  /// The function whose body this is; `None` for a module.
  func: Option<usize>,
  /// Functions defined while this body ran.
  defined: Vec<usize>,
}

impl FnCtx {
  fn return_ty(&self) -> Ty {
    match &self.ret {
      Some(ret) if !self.saw_unsupported => ret.clone(),
      // No path returns (it always raises), or we cannot see every `return`.
      _ => Ty::Unknown,
    }
  }
}

/// How far a module has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModuleState {
  NotStarted,
  /// Its body is being run; a module importing it now sees what it has defined so far.
  Running,
  Done,
}

pub struct TyCheck<'m> {
  /// Every module of the project.
  modules: &'m [Module],
  index: &'m ProjectIndex,
  states: Vec<ModuleState>,
  /// The module whose code is being inferred, and its index. Expression ids are this module's.
  module: &'m Module,
  current: usize,
  /// Per module.
  pub diagnostics: Vec<DiagnosticBundle>,
  /// Per module: the type of every expression as seen from its definition site (for hover /
  /// inlay hints).
  pub expr_tys: Vec<ArenaMap<ExprId, Ty>>,
  /// Per module: the inferred signature of every function definition.
  pub signatures: Vec<Vec<Signature>>,
  /// Names of the classes and functions enclosing the definition being inferred.
  qualname: Vec<String>,
  functions: Vec<FuncInfo<'m>>,
  classes: Vec<ClassInfo>,
  /// State of the control-flow path being inferred.
  scope: Scope,
  /// Innermost last; `fn_stack[0]` is the module body.
  fn_stack: Vec<FnCtx>,
  /// For each enclosing loop, the path states that left its body through `break` / `continue`.
  loop_exits: Vec<Vec<Scope>>,
  /// Greater than zero while a function body is being re-evaluated for a call.
  call_depth: u32,
  next_activation: u32,
  next_object: u32,
  /// Greater than zero during a pass whose diagnostics a later pass will repeat.
  quiet: u32,
  /// The classes whose bodies are being inferred, innermost last.
  class_stack: Vec<usize>,
}

impl<'m> TyCheck<'m> {
  /// A checker for the project's modules; `index` names them in the same order.
  pub fn new(modules: &'m [Module], index: &'m ProjectIndex) -> Self {
    let count = modules.len();
    Self {
      modules,
      index,
      states: vec![ModuleState::NotStarted; count],
      module: &modules[0],
      current: 0,
      diagnostics: vec![DiagnosticBundle::default(); count],
      expr_tys: (0..count).map(|_| ArenaMap::default()).collect(),
      signatures: vec![Vec::new(); count],
      qualname: Vec::new(),
      functions: Vec::new(),
      classes: Vec::new(),
      scope: Scope::default(),
      fn_stack: Vec::new(),
      loop_exits: Vec::new(),
      call_depth: 0,
      // A module's frame has the module's index as its activation.
      next_activation: count as u32,
      next_object: 0,
      quiet: 0,
      class_stack: Vec::new(),
    }
  }

  /// Types of the module-level bindings of module `id`, in definition order.
  pub fn globals(&self, id: usize) -> IndexMap<String, Ty> {
    self.scope.module_variables(id)
  }

  /// The path of the file function `func` is defined in, if that is not the module being
  /// checked: where a diagnostic's label about the function has to point.
  fn file_of(&self, func: usize) -> Option<String> {
    let module = self.functions[func].module;
    (module != self.current).then(|| self.index.paths[module].clone())
  }

  /// Reports a diagnostic, unless a call is being evaluated: the definition-site pass already
  /// reported whatever the body gets wrong regardless of its arguments.
  fn report(&mut self, diagnostic: Diagnostic) {
    if self.call_depth == 0 && self.quiet == 0 {
      self.diagnostics[self.current].push(diagnostic);
    }
  }

  fn error(&mut self, code: &str, message: String, span: TextRange) {
    self.report(Diagnostic::error(code, message, span));
  }

  fn infer_block(&mut self, stmts: &'m [Stmt]) -> Flow {
    for stmt in stmts {
      if self.infer_stmt(stmt) == Flow::Exit {
        // Whatever follows is unreachable on this path.
        return Flow::Exit;
      }
    }
    Flow::Next
  }

  fn infer_stmt(&mut self, stmt: &'m Stmt) -> Flow {
    match stmt {
      Stmt::Assign { target, value } => {
        let ty = self.infer_expr(*value);
        // Unpacking a parameter iterates over it.
        if let (AssignTarget::Tuple(_), Expr::Name(name)) = (target, &self.module.exprs[*value]) {
          self.scope.constrain_param_elements(name, &Ty::Unknown);
        }
        self.assign(target, ty);
      }
      Stmt::FunctionDef(def) => {
        let ty = self.infer_function_def(def);
        // A decorator may replace the function with anything, and may call it at any time, so
        // whatever it does to the state around it may already have happened.
        let ty = match ty {
          Ty::Function { id, .. } if def.is_decorated => {
            self.release_function(id);
            Ty::Unknown
          }
          ty => ty,
        };
        self.bind(&def.name, ty);
      }
      Stmt::ClassDef(def) => {
        // The bases are evaluated where the class statement is.
        let mut bases = Vec::new();
        let mut opaque = def.has_unknown_bases;
        for base in &def.bases {
          match self.infer_expr(*base) {
            Ty::Class { id, .. } => bases.push(id),
            // Every class inherits from `object`; naming it adds nothing.
            _ if matches!(&self.module.exprs[*base], Expr::Name(name) if name == "object" && self.scope.lookup(name).is_none()) =>
              {}
            _ => opaque = true,
          }
        }
        let id = self.classes.len();
        opaque |= bases.iter().any(|base| self.classes[*base].opaque);
        let mro = match linearize(id, &bases, &self.classes) {
          Some(mro) => mro,
          // Python would reject the class; we just stop claiming to know what it inherits.
          None => {
            opaque = true;
            vec![id]
          }
        };
        // Registered before its body is inferred, so its methods know which class they are in.
        self.classes.push(ClassInfo {
          attrs: IndexMap::new(),
          mro,
          opaque,
        });

        self.scope.push(Frame::class());
        self.qualname.push(def.name.clone());
        self.class_stack.push(id);
        self.infer_block(&def.body);
        self.class_stack.pop();
        self.qualname.pop();
        let mut attrs = self.scope.pop().vars;
        // A class is not part of any one path's state, so an object held in a class attribute
        // cannot be followed as it changes. Nothing is claimed about what it holds.
        for ty in attrs.values_mut() {
          ty.walk_mut(&mut |ty| {
            if ty.object_ref().is_some() {
              ty.forget_contents();
            }
            true
          });
        }
        self.classes[id].attrs = attrs;
        let name = def.name.clone();
        // A decorator may replace the class, or (like `dataclass`) give it methods we cannot see.
        let ty = if def.is_decorated {
          Ty::Unknown
        } else {
          Ty::Class { id, name }
        };
        self.bind(&def.name, ty);
      }
      Stmt::Return { value } => {
        let ty = value.map_or(Ty::None, |value| self.infer_expr(value));
        self.record_return(ty);
        return Flow::Exit;
      }
      Stmt::Raise { value } => {
        if let Some(value) = value {
          self.infer_expr(*value);
        }
        // A path that raises does not complete, so it says nothing about what callers must
        // provide for the function to work.
        return Flow::Exit;
      }
      Stmt::If { test, body, orelse } => return self.infer_if(*test, body, orelse),
      Stmt::While { test, body } => self.infer_while(*test, body),
      Stmt::For { target, iter, body } => self.infer_for(target, *iter, body),
      Stmt::Break | Stmt::Continue => {
        if let Some(exits) = self.loop_exits.last_mut() {
          exits.push(self.scope.clone());
        }
        return Flow::Exit;
      }
      Stmt::Pass => {}
      Stmt::Import(aliases) => self.infer_import(aliases),
      Stmt::ImportFrom {
        level,
        module,
        names,
      } => self.infer_import_from(*level, module.as_deref(), names),
      Stmt::Global(names) => self.scope.declare(names, Declared::Global),
      Stmt::Nonlocal(names) => self.scope.declare(names, Declared::Nonlocal),
      Stmt::Expr(expr) => {
        self.infer_expr(*expr);
      }
      Stmt::Unsupported {
        binds,
        reads,
        calls,
        ..
      } => {
        if let Some(ctx) = self.fn_stack.last_mut() {
          ctx.saw_unsupported = true;
        }
        // The statement still runs: whatever it may rebind or mutate is no longer what we knew.
        for name in reads {
          self.escape_name(name);
        }
        for name in calls {
          self.call_unseen(name);
        }
        for name in binds {
          self.bind(name, Ty::Unknown);
        }
      }
    }
    Flow::Next
  }

  /// Records that the current path returns `ty`, along with what it required of each parameter.
  fn record_return(&mut self, ty: Ty) {
    let frame = self.scope.current_frame();
    let Some(ctx) = self.fn_stack.last_mut() else {
      return;
    };
    ctx.ret = Some(match &ctx.ret {
      Some(ret) => ret.join(&ty),
      None => ty,
    });
    let path: Vec<Ty> = ctx
      .params
      .iter()
      .map(|param| frame.param_constraint(param))
      .collect();
    ctx.constraints = Some(match &ctx.constraints {
      Some(constraints) => constraints
        .iter()
        .zip(&path)
        .map(|(a, b)| a.join_constraint(b))
        .collect(),
      None => path,
    });
    let frame = frame.clone();
    match &mut ctx.exit_frame {
      Some(exit) => exit.merge(frame),
      None => ctx.exit_frame = Some(frame),
    }
  }

  /// Binds `target` to a value of type `ty`.
  fn assign(&mut self, target: &'m AssignTarget, ty: Ty) {
    match target {
      AssignTarget::Name(name) => self.bind(name, ty),
      AssignTarget::Attribute { object, attr } => self.assign_attribute(*object, attr, ty),
      AssignTarget::Subscript { object, index } => {
        let object_ty = self.infer_expr(*object);
        let index_ty = self.infer_expr(*index);
        self.assign_item(*object, &object_ty, index_ty, ty);
      }
      AssignTarget::Tuple(names) => {
        for (name, ty) in names.iter().zip(ty.unpack(names.len())) {
          self.bind(name, ty);
        }
      }
    }
  }

  /// Infers a function body in a fresh frame, returning what its paths did and the state of its
  /// frame on return (joined over every `return`).
  fn infer_body(&mut self, def: &'m FunctionDef, ctx: FnCtx, mut frame: Frame) -> (FnCtx, Frame) {
    frame.activation = self.next_activation;
    self.next_activation += 1;
    self.fn_stack.push(ctx);
    self.scope.push(frame);
    // Loops of the caller are not ours to `break` out of.
    let loop_exits = std::mem::take(&mut self.loop_exits);
    if self.infer_block(&def.body) == Flow::Next {
      // Falling off the end returns `None`.
      self.record_return(Ty::None);
    }
    self.loop_exits = loop_exits;
    let last = self.scope.pop();
    let mut ctx = self.fn_stack.pop().unwrap();
    // No path returns only when every path raises.
    let frame = ctx.exit_frame.take().unwrap_or(last);
    // This run is over; the functions it defined keep the frames they closed over.
    if !ctx.defined.is_empty() {
      let mut captured = self.scope.enclosing_function_frames();
      captured.push(frame.clone());
      for id in &ctx.defined {
        self.functions[*id].captured = Some(captured.clone());
      }
    }
    (ctx, frame)
  }

  /// Infers a definition on its own: parameters start unconstrained and pick up duck constraints
  /// from how the body uses them.
  fn infer_function_def(&mut self, def: &'m FunctionDef) -> Ty {
    let id = self.functions.len();
    let home = self.scope.home_activation();
    self.functions.push(FuncInfo {
      def,
      module: self.current,
      home_is_module: (home as usize) < self.modules.len(),
      home,
      captured: None,
      effects: Vec::new(),
      released: false,
      class: self
        .class_stack
        .last()
        .copied()
        .filter(|_| self.scope.in_class_body()),
    });
    if let Some(enclosing) = self.fn_stack.last_mut() {
      enclosing.defined.push(id);
    }

    let ctx = FnCtx {
      func: Some(id),
      params: def.params.iter().map(|param| param.name.clone()).collect(),
      ..FnCtx::default()
    };
    let frame = Frame::for_definition(def.params.iter().map(|param| param.name.as_str()));
    // The body does not run now. Infer it against a copy of the state, so nothing it does is
    // taken to have happened, and without the current values of the variables around it, which
    // may differ by the time it is called.
    let outer = self.scope.clone();
    self.scope.forget_values();
    let before = self.scope.clone();
    self.qualname.push(format!("{}.<locals>", def.name));
    let (ctx, _) = self.infer_body(def, ctx, frame);
    self.qualname.pop();
    self.functions[id].effects = self.scope.changed_names(&before);
    self.scope = outer;

    let mut constraints = ctx.constraints.clone().unwrap_or_default().into_iter();
    let params: Vec<(String, Ty)> = def
      .params
      .iter()
      .map(|param| {
        let constraint = constraints.next().unwrap_or(Ty::Unknown);
        (param.name.clone(), constraint)
      })
      .collect();
    // Calling a generator or coroutine function does not give what its body returns.
    // TODO: generator and coroutine types.
    let ret = if def.is_deferred {
      Ty::Unknown
    } else {
      ctx.return_ty()
    };

    // Record the definition-site view only: not re-evaluations for a call, nor passes that
    // will be repeated.
    if self.call_depth == 0 && self.quiet == 0 {
      let mut name = self.qualname.join(".");
      if !name.is_empty() {
        name.push('.');
      }
      name.push_str(&def.name);
      let signature = Signature {
        name,
        span: def.name_span,
        params: def
          .params
          .iter()
          .zip(&params)
          .map(|(param, (_, constraint))| SignatureParam {
            name: param.name.clone(),
            constraint: constraint.clone(),
            has_default: param.has_default,
            keyword_only: param.kind == ParamKind::KeywordOnly,
          })
          .collect(),
        has_varargs: def.has_varargs,
        has_kwargs: def.has_kwargs,
        ret: ret.clone(),
      };
      // A definition reached on several paths (e.g. after a branch that returns) is one
      // function; keep its latest signature.
      let signatures = &mut self.signatures[self.current];
      match signatures.iter_mut().find(|s| s.span == def.name_span) {
        Some(existing) => *existing = signature,
        None => signatures.push(signature),
      }
    }

    Ty::Function {
      id,
      params,
      ret: Box::new(ret),
    }
  }

  /// Binds `name` in the current scope. If code we do not evaluate can reach the name at any
  /// time, the value is as good as handed to that code.
  fn bind(&mut self, name: &str, ty: Ty) {
    let ty = match self.scope.volatility(name) {
      None => ty,
      Some(rebound) => {
        self.escape(&ty);
        let mut ty = if rebound { Ty::Unknown } else { ty };
        ty.walk_mut(&mut |ty| {
          if ty.object_ref().is_some() {
            ty.forget_contents();
          }
          true
        });
        ty
      }
    };
    self.scope.define(name, ty);
  }

  /// Forgets what inferring the body of function `id` changed outside it. This is what the body
  /// does as far as it could be followed, including through the functions it calls.
  fn apply_effects(&mut self, id: usize) {
    for name in self.functions[id].effects.clone() {
      self.escape_name(&name);
      // Not an object whose contents were just forgotten: the variable itself was rebound.
      if self
        .scope
        .lookup(&name)
        .is_some_and(|ty| ty.object_ref().is_none())
      {
        self.scope.narrow(&name, Ty::Unknown);
      }
    }
  }

  /// Function `id` is now held by code we do not evaluate (a decorator, a registry, a generator
  /// that has not run yet), which may call it at any time. Every name its body can reach is
  /// volatile from here on: whatever the name holds, now or later, the function may change.
  fn release_function(&mut self, id: usize) {
    if std::mem::replace(&mut self.functions[id].released, true) {
      return;
    }
    let def = self.def(id);
    for name in &def.rebinds {
      self.scope.mark_volatile(name, true);
      self.scope.narrow(name, Ty::Unknown);
    }
    for name in &def.free_names {
      self.scope.mark_volatile(name, false);
      // A function it reaches is released in turn, through `escape`.
      self.escape_name(name);
    }
    self.apply_effects(id);
  }

  /// Function `id` may be running right now, called by code we do not evaluate: whatever its
  /// body can reach may have changed. `seen` stops recursive functions from looping.
  fn run_unseen(&mut self, id: usize, seen: &mut Vec<usize>) {
    if seen.contains(&id) {
      return;
    }
    seen.push(id);
    let def = self.def(id);
    for name in &def.rebinds {
      self.scope.narrow(name, Ty::Unknown);
    }
    for name in &def.free_names {
      match self.scope.lookup(name).cloned() {
        Some(Ty::Function { id, .. }) => self.run_unseen(id, seen),
        Some(ty) => self.escape(&ty),
        None => {}
      }
    }
    self.apply_effects(id);
  }

  /// Code we do not evaluate calls whatever `name` holds.
  fn call_unseen(&mut self, name: &str) {
    match self.scope.lookup(name).cloned() {
      Some(Ty::Function { id, .. }) => self.run_unseen(id, &mut Vec::new()),
      Some(Ty::BoundMethod { receiver, function }) => {
        if let Ty::Function { id, .. } = *function {
          self.run_unseen(id, &mut Vec::new());
        }
        self.escape(&receiver);
      }
      // Instantiating a class does not change anything that exists.
      Some(Ty::Class { .. }) | None => {}
      Some(ty) => self.escape(&ty),
    }
  }

  /// The definition of function `id`.
  fn def(&self, id: usize) -> &'m FunctionDef {
    self.functions[id].def
  }

  /// `object.attr = value`
  fn assign_attribute(&mut self, object: ExprId, attr: &str, value: Ty) {
    let object_ty = self.infer_expr(object);
    self.write_attribute(&object_ty, attr, &value, true);
    // Whatever else may be the same object, the variable written through certainly is.
    if let Expr::Name(name) = &self.module.exprs[object]
      && let Some(Ty::Instance { attrs, .. }) = self.scope.lookup_mut(name)
    {
      attrs.insert(attr.to_string(), value);
    }
  }

  /// Gives up on what is known about a value that code we do not evaluate got hold of. It may
  /// change any object in the value, so each is forgotten wherever the program state holds it,
  /// and it may call any function in the value, now or later.
  fn escape(&mut self, ty: &Ty) {
    let mut functions = Vec::new();
    ty.functions(&mut functions);
    for id in functions {
      self.release_function(id);
    }

    let mut escaped = Vec::new();
    ty.objects(&mut escaped);

    // Whoever holds an instance, or a class, can call its methods.
    let mut classes: Vec<usize> = escaped
      .iter()
      .filter_map(|object| match object.kind {
        ObjectKind::Instance(class) => Some(class),
        _ => None,
      })
      .collect();
    if let Ty::Class { id, .. } = ty {
      classes.push(*id);
    }
    for class in classes {
      let methods: Vec<usize> = self.classes[class]
        .mro
        .iter()
        .flat_map(|class| self.classes[*class].attrs.values())
        .filter_map(|attr| match attr {
          Ty::Function { id, .. } => Some(*id),
          _ => None,
        })
        .collect();
      for id in methods {
        self.release_function(id);
      }
    }

    if escaped.is_empty() {
      return;
    }
    self.scope.walk_values_mut(&mut |ty| {
      // An object that only may be one of the escaped ones is forgotten too.
      if let Some(object) = ty.object_ref()
        && escaped.iter().any(|escaped| escaped.may_be(&object))
      {
        ty.forget_contents();
      }
      true
    });
  }

  /// [`TyCheck::escape`] for the value of `expr`, which has type `ty`.
  fn escape_expr(&mut self, expr: ExprId, ty: &Ty) {
    match &self.module.exprs[expr] {
      Expr::Name(name) => self.escape_name(name),
      _ => self.escape(ty),
    }
  }

  /// [`TyCheck::escape`] for the value of variable `name`.
  fn escape_name(&mut self, name: &str) {
    if let Some(ty) = self.scope.lookup(name).cloned() {
      self.escape(&ty);
    }
  }

  /// A new identity, for an object created at this point.
  fn fresh_object(&mut self) -> Option<u32> {
    self.next_object += 1;
    Some(self.next_object)
  }

  /// Sets `attr` on the object(s) `object` stands for, wherever the program state holds them.
  /// Every copy with the same identity is that object and gets the value. For a copy that only
  /// may be the object (an unknown identity on either side, or `certain` being false because
  /// `object` is one of several possibilities) the attribute becomes `Unknown`.
  fn write_attribute(&mut self, object: &Ty, attr: &str, value: &Ty, certain: bool) {
    match object {
      Ty::Instance {
        class, identity, ..
      } => {
        let (class, identity) = (*class, *identity);
        self.scope.walk_values_mut(&mut |ty| {
          let Ty::Instance {
            class: other_class,
            identity: other,
            attrs,
            ..
          } = ty
          else {
            return true;
          };
          if *other_class != class {
            return true;
          }
          if certain && identity.is_some() && *other == identity {
            attrs.insert(attr.to_string(), value.clone());
          } else if identity.is_none() || other.is_none() || *other == identity {
            // Not a union of old and new: whether this is the object written to is a guess,
            // and a guessed possibility must not be reported on as if a path led to it.
            if attrs.get(attr) != Some(value) {
              attrs.insert(attr.to_string(), Ty::Unknown);
            }
          }
          true
        });
      }
      Ty::Module(module) => {
        if let Some(id) = self.index.module(module) {
          self.scope.set_module_variable(id, attr, value.clone());
        }
      }
      // Classes are not part of a path's state, so the attribute is unknown on every path.
      Ty::Class { id, .. } => {
        let attrs = &mut self.classes[*id].attrs;
        if attrs.get(attr) != Some(value) {
          attrs.insert(attr.to_string(), Ty::Unknown);
        }
      }
      Ty::Union(members) => {
        for member in members {
          self.write_attribute(member, attr, value, false);
        }
      }
      _ => {}
    }
  }

  fn infer_expr(&mut self, id: ExprId) -> Ty {
    let module = self.module;
    let ty = match &module.exprs[id] {
      Expr::Int(value) => Ty::Int(Some(*value)),
      Expr::Float(value) => Ty::Float(Some(*value)),
      Expr::Str(value) => Ty::Str(Some(value.clone())),
      Expr::Bool(value) => Ty::Bool(Some(*value)),
      Expr::None => Ty::None,
      // Builtins and imports are not modelled yet, so an unresolved name is not an error.
      Expr::Name(name) => self.scope.lookup(name).cloned().unwrap_or(Ty::Unknown),
      Expr::Attribute { object, attr } => {
        let object_ty = self.infer_expr(*object);
        self.infer_attribute(id, *object, &object_ty, attr)
      }
      Expr::Call {
        callee,
        args,
        keywords,
      } => self.infer_call(id, *callee, args, keywords),
      Expr::List(items) => {
        let elements = self.infer_elements(items);
        Ty::List(Box::new(elements), self.fresh_object())
      }
      Expr::Set(items) => {
        let elements = self.infer_elements(items);
        Ty::Set(Box::new(elements), self.fresh_object())
      }
      Expr::Tuple(items) => Ty::Tuple(items.iter().map(|item| self.infer_expr(*item)).collect()),
      Expr::Dict(items) => {
        let (keys, values): (Vec<ExprId>, Vec<ExprId>) = items.iter().copied().unzip();
        // Evaluate in source order: key, value, key, value.
        let mut key_tys = Vec::new();
        let mut value_tys = Vec::new();
        for (key, value) in keys.into_iter().zip(values) {
          key_tys.push(self.infer_expr(key));
          value_tys.push(self.infer_expr(value));
        }
        Ty::Dict {
          key: Box::new(collections::element_of(key_tys)),
          value: Box::new(collections::element_of(value_tys)),
          identity: self.fresh_object(),
        }
      }
      Expr::Subscript { object, index } => {
        let object_ty = self.infer_expr(*object);
        let index_ty = self.infer_expr(*index);
        self.infer_subscript(&object_ty, &index_ty, module.span(id))
      }
      Expr::Binary { op, lhs, rhs } => {
        let lhs = self.infer_expr(*lhs);
        let rhs = self.infer_expr(*rhs);
        self.infer_binary(*op, &lhs, &rhs, module.span(id))
      }
      Expr::Unary { op, operand } => {
        let operand = self.infer_expr(*operand);
        ops::infer_unary(*op, &operand)
      }
      Expr::Compare { op, lhs, rhs } => {
        let lhs = self.infer_expr(*lhs);
        let rhs = self.infer_expr(*rhs);
        ops::infer_compare(*op, &lhs, &rhs)
      }
      Expr::BoolOp { op, lhs, rhs } => {
        // `and` evaluates its right side only when the left is truthy; `or` when it is falsy.
        let rhs_when = *op == BoolOp::And;
        let (lhs, rhs) = (*lhs, *rhs);
        let lhs_ty = self.infer_expr(lhs);
        match lhs_ty.truthiness() {
          Some(truth) if truth == rhs_when => self.infer_expr(rhs),
          Some(_) => lhs_ty,
          None if rhs_when => {
            self.infer_either(lhs, |this| this.infer_expr(rhs), |_| lhs_ty.clone())
          }
          None => self.infer_either(lhs, |_| lhs_ty.clone(), |this| this.infer_expr(rhs)),
        }
      }
      Expr::IfExp { test, body, orelse } => {
        let (test, body, orelse) = (*test, *body, *orelse);
        match self.infer_expr(test).truthiness() {
          Some(true) => self.infer_expr(body),
          Some(false) => self.infer_expr(orelse),
          None => self.infer_either(
            test,
            |this| this.infer_expr(body),
            |this| this.infer_expr(orelse),
          ),
        }
      }
      Expr::Suspend(value) => {
        if let Some(value) = value {
          self.infer_expr(*value);
        }
        Ty::Unknown
      }
      Expr::Named { target, value } => {
        let ty = self.infer_expr(*value);
        self.bind(target, ty.clone());
        ty
      }
      Expr::Unsupported {
        binds,
        reads,
        calls,
      } => {
        for name in reads {
          self.escape_name(name);
        }
        for name in calls {
          self.call_unseen(name);
        }
        for name in binds {
          self.bind(name, Ty::Unknown);
        }
        Ty::Unknown
      }
    };
    if self.call_depth == 0 {
      self.expr_tys[self.current].insert(id, ty.clone());
    }
    ty
  }

  /// The type of `object.attr`, where `object` (already inferred as `object_ty`) is the
  /// expression the attribute is read from. Reading from a parameter constrains it.
  fn infer_attribute(&mut self, id: ExprId, object: ExprId, object_ty: &Ty, attr: &str) -> Ty {
    // The object's attributes can be changed through its `__dict__` without our seeing it.
    if attr == "__dict__" {
      self.escape_expr(object, object_ty);
    }
    let constrained = match &self.module.exprs[object] {
      Expr::Name(name) => self.scope.constrain_param(name, attr),
      _ => None,
    };
    constrained.unwrap_or_else(|| self.attribute_ty(object_ty, attr, self.module.span(id)))
  }

  /// The attribute `attr` that `class` defines or inherits: the first one found along its
  /// method resolution order.
  pub(super) fn class_attribute(&self, class: usize, attr: &str) -> Option<&Ty> {
    let mro = &self.classes[class].mro;
    mro
      .iter()
      .find_map(|class| self.classes[*class].attrs.get(attr))
  }

  /// Whether an instance of `class` is an instance of `target`, when that is certain either way.
  pub(super) fn is_subclass(&self, class: usize, target: usize) -> Option<bool> {
    let info = &self.classes[class];
    if info.mro.contains(&target) {
      Some(true)
    } else if info.opaque {
      // It may inherit from `target` through a base we cannot see.
      None
    } else {
      Some(false)
    }
  }

  /// Whether `object` has attribute `attr`, when that is certain either way.
  fn has_attribute(&self, object: &Ty, attr: &str) -> Option<bool> {
    match object {
      Ty::Instance { class, attrs, .. } => {
        if attrs.contains_key(attr) || self.class_attribute(*class, attr).is_some() {
          Some(true)
        } else if self.classes[*class].opaque || is_dunder(attr) {
          None
        } else {
          Some(false)
        }
      }
      _ => None,
    }
  }

  /// What looking up `attr` on `receiver` gives for the class-level value `found`: a method
  /// bound to the receiver, or the value itself.
  fn bind_method(receiver: &Ty, found: &Ty) -> Ty {
    match found {
      function @ Ty::Function { .. } => Ty::BoundMethod {
        receiver: Box::new(receiver.clone()),
        function: Box::new(function.clone()),
      },
      value => value.clone(),
    }
  }

  /// The type of `object.attr`, or `None` when `object` certainly has no such attribute.
  fn lookup_attribute(&self, object: &Ty, attr: &str) -> Option<Ty> {
    match object {
      Ty::Instance { class, attrs, .. } => {
        if let Some(ty) = attrs.get(attr) {
          return Some(ty.clone());
        }
        match self.class_attribute(*class, attr) {
          Some(found) => Some(Self::bind_method(object, found)),
          None if self.classes[*class].opaque || is_dunder(attr) => Some(Ty::Unknown),
          None => None,
        }
      }
      // Through the class itself a method is a plain function: `Base.method(self, ...)`.
      // Classes have attributes of their own too (`__name__`, `mro`), so a miss is not an error.
      Ty::Class { id, .. } => Some(
        self
          .class_attribute(*id, attr)
          .cloned()
          .unwrap_or(Ty::Unknown),
      ),
      Ty::Super { class, receiver } => {
        let Ty::Instance { class: actual, .. } = &**receiver else {
          return Some(Ty::Unknown);
        };
        // The classes after `class` in the order of the object the method was called on,
        // which is not necessarily `class`'s own order.
        let info = &self.classes[*actual];
        let after = info.mro.iter().skip_while(|c| *c != class).skip(1);
        let found = after
          .into_iter()
          .find_map(|class| self.classes[*class].attrs.get(attr));
        match found {
          Some(found) => Some(Self::bind_method(receiver, found)),
          // `object` supplies `__init__` and the like.
          None if info.opaque || is_dunder(attr) => Some(Ty::Unknown),
          None => None,
        }
      }
      Ty::Duck(attrs) => Some(attrs.get(attr).map_or(Ty::Unknown, |attr| attr.ty.clone())),
      Ty::Module(module) => Some(self.module_attribute(module, attr)),
      Ty::Union(members) => {
        let found: Vec<Ty> = members
          .iter()
          .filter_map(|member| self.lookup_attribute(member, attr))
          .collect();
        if found.is_empty() {
          None
        } else if found.len() < members.len() {
          // Missing on some paths only. Paths are often correlated in ways we do not track, so
          // this is not reported.
          Some(Ty::Unknown)
        } else {
          Some(Ty::union(found))
        }
      }
      // TODO: attributes of builtin types and of classes themselves.
      _ => Some(Ty::Unknown),
    }
  }

  fn attribute_ty(&mut self, object: &Ty, attr: &str, span: TextRange) -> Ty {
    self.lookup_attribute(object, attr).unwrap_or_else(|| {
      self.error(
        "type::missing-attribute",
        format!("`{object}` has no attribute `{attr}`"),
        span,
      );
      Ty::Error
    })
  }
}
