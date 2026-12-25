//! What a call of a function may do, worked out once from its body, for any arguments: its
//! *effect summary*. A call that is not followed (a limit, or a budget that ran out) falls back
//! on it, applied to what the call was handed, instead of on everything the function can reach.
//!
//! A summary says what the body may do to *places*: what was handed for a parameter, what a
//! name outside the function holds, or what a call it makes returns, each followed by
//! attributes (`self.items`) or by anything held further in (`items[0]`, iteration). It is
//! worked out without regard to order or to which branch runs: an effect it lists may happen,
//! any number of times. What a local name may hold is every place assigned to it anywhere in
//! the body. The effects are:
//!
//! - **Write**: an attribute of what a place holds may be set to what other places hold.
//! - **Mutate**: what a place holds may be changed in place (an item set, a list appended to),
//!   and may then hold what other places hold.
//! - **HandOn**: what a place holds may be kept by code that is not followed (it is raised, set
//!   on a name outside, or captured by a function that may run later).
//! - **Call**: something is called. Which callee, and so what it does, is decided where the
//!   summary is applied, from what the places hold then: a function of the project brings its
//!   own summary, applied to the values handed; anything else is code not followed, handed the
//!   arguments. Operations that may run a method of the project (`for`, `x[i]`, an attribute a
//!   descriptor answers) are calls of the method they run, if there is one.
//!
//! Effects of functions defined in the body (and of generator expressions not consumed where
//! they are written) are taken *later*: they may run at any time, so what they would change is
//! handed on rather than changed.
//!
//! A body whose effects are not listed this way (`exec`, `locals()`, an `import` in it) has no
//! summary: a call of it that is not followed is handled as before, as code not followed that
//! reaches everything the function reads. That is what [`Unfinished`](summary) means here.

use std::collections::BTreeSet;

use crate::hash::HashMap;

use hir::{
  AssignTarget, BinaryOp, Comprehension, ComprehensionKind, Expr, ExprId, FunctionDef, Module,
  Stmt, UnaryOp,
};

mod apply;
pub(super) use apply::Applied;

/// How many attributes a place may go through before the rest is taken as anything held
/// further in: a loop walking a linked list would otherwise make places without end.
const MAX_PATH: usize = 4;

/// How many places a local name may hold before it is taken to hold anything its roots reach.
const MAX_PLACES: usize = 16;

/// How many times the body is gone through for what its local names may hold to settle.
const MAX_PASSES: usize = 8;

/// The methods of lists, sets and dicts that change them, and may make them hold their
/// arguments.
pub(super) const MUTATING_METHODS: &[&str] = &[
  "append",
  "extend",
  "insert",
  "remove",
  "pop",
  "clear",
  "update",
  "setdefault",
  "add",
  "discard",
  "sort",
  "reverse",
  "popitem",
  "appendleft",
  "extendleft",
  "popleft",
  "rotate",
  "difference_update",
  "intersection_update",
  "symmetric_difference_update",
  "__setitem__",
  "__delitem__",
  "__iadd__",
];

/// Where something the body works with is, as far as the code calling it can tell.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Root {
  /// What was handed for a parameter: the named ones in order, then `*args` (what it holds),
  /// then `**kwargs` (its values).
  Param(usize),
  /// What a name outside the function holds when it runs.
  Free(String),
  /// What an operation written at an expression gives.
  Result(Site),
  /// A list, tuple, set or dict the body makes, written at an expression. Only within the
  /// summary being built: in a finished one it stands for what it holds.
  New(u32),
  /// A value nothing is known about: a parameter of a function defined in the body, a name
  /// bound by code that is not followed.
  Unknown,
}

/// What a [`Root::Result`] is the result of: the operation, and the expression it is written at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Site {
  pub expr: u32,
  pub kind: SiteKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum SiteKind {
  /// A call written out.
  Call,
  /// Reading an attribute, if a method answers it (a property, a descriptor, `__getattr__`).
  Read,
  /// `__iter__`, of a `for` or of what a builtin goes through.
  Iter,
  /// `__getitem__`.
  Item,
  /// `__enter__`, of a `with`.
  Enter,
  /// Another operation the syntax runs a method for (`__eq__`, `__len__`, `__exit__`).
  Other,
}

/// A step from what a place holds to what another does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Step {
  Attr(String),
  /// Itself, or what it holds directly: an item of a collection, a value of an attribute.
  /// Taken as itself too, so that a tuple a summary does not follow (one an `enumerate` gives,
  /// say) is the same as its items.
  Item,
  /// Anything it holds, at any depth, itself included: a path too long to follow.
  Deep,
  /// Not the value itself but a list, tuple, set or dict the body made that holds it. Last in
  /// a finished summary's places only. Where it is followed further, it is the value; where
  /// the state is to hold it, it is handed on instead, since what holds it is not followed.
  Inside,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Place {
  pub root: Root,
  pub path: Vec<Step>,
}

impl Place {
  fn at(root: Root) -> Place {
    Place {
      root,
      path: Vec::new(),
    }
  }
}

pub(super) type Places = BTreeSet<Place>;

/// The places a finished summary names somewhere, as the numbers of theirs in [`Summary::nodes`].
#[derive(Debug, Default)]
pub(super) struct Held(pub Vec<HeldPlace>);

#[derive(Clone, Copy, Debug)]
pub(super) struct HeldPlace {
  pub node: usize,
  /// It ends in [`Step::Inside`].
  pub inside: bool,
}

/// A place of a finished summary, as a step from another. Most places of a body go through a few
/// others (`self.a.b`, `self.a.c`), so each is one of these and is resolved once.
#[derive(Debug, PartialEq, Eq, Hash, Clone)]
pub(super) enum Node {
  Root(Root),
  /// One step further than the node of that number. Never [`Step::Inside`], which goes nowhere.
  Step(usize, Step),
}

/// The nodes of a summary being finished.
#[derive(Default)]
struct Nodes {
  list: Vec<Node>,
  known: HashMap<Node, usize>,
}

impl Nodes {
  fn number(&mut self, node: Node) -> usize {
    *self.known.entry(node).or_insert_with_key(|node| {
      self.list.push(node.clone());
      self.list.len() - 1
    })
  }

  fn hold(&mut self, places: Places) -> Held {
    let hold = |place: Place| {
      let inside = place.path.last() == Some(&Step::Inside);
      let mut node = self.number(Node::Root(place.root));
      for step in place.path {
        if step != Step::Inside {
          node = self.number(Node::Step(node, step));
        }
      }
      HeldPlace { node, inside }
    };
    Held(places.into_iter().map(hold).collect())
  }
}

/// What is called. `P` is how its places are named: as [`Places`] while the summary is being built,
/// as [`Held`] once it is finished.
#[derive(Clone, Debug)]
pub(super) enum Callee<P> {
  /// Whatever the places hold.
  Value(P),
  /// `receiver.attr(...)`: a method of what the receiver holds, or one of a list's, set's or
  /// dict's.
  Method { receiver: P, attr: String },
  /// The method `name` that syntax runs on what the receiver holds (`__iter__` for `for`), if
  /// it is one of the project's. Otherwise nothing that is followed runs.
  Implicit {
    receiver: P,
    name: &'static str,
  },
  /// Reading `attr`: a property's getter, a descriptor's `__get__`, `__getattr__`.
  Read { receiver: P, attr: String },
  /// `super().attr(...)`, or `super(class, receiver).attr(...)`.
  Super {
    class: Option<P>,
    receiver: P,
    attr: String,
  },
}

#[derive(Clone, Debug)]
pub(super) enum Effect<P> {
  Write {
    object: P,
    attr: String,
    value: P,
  },
  Mutate {
    object: P,
    stored: P,
  },
  HandOn(P),
  Call {
    site: Site,
    callee: Callee<P>,
    positional: Vec<P>,
    keywords: Vec<(String, P)>,
    /// Arguments that may go to any parameter (`f(*items)`).
    unknown: P,
  },
}

impl<P> Callee<P> {
  /// The same, with its places named as `name` names them.
  fn named<Q>(self, name: &mut impl FnMut(P) -> Q) -> Callee<Q> {
    match self {
      Callee::Value(places) => Callee::Value(name(places)),
      Callee::Method { receiver, attr } => Callee::Method {
        receiver: name(receiver),
        attr,
      },
      Callee::Implicit { receiver, name: method } => Callee::Implicit {
        receiver: name(receiver),
        name: method,
      },
      Callee::Read { receiver, attr } => Callee::Read {
        receiver: name(receiver),
        attr,
      },
      Callee::Super {
        class,
        receiver,
        attr,
      } => Callee::Super {
        class: class.map(&mut *name),
        receiver: name(receiver),
        attr,
      },
    }
  }
}

impl<P> Effect<P> {
  /// See [`Callee::named`].
  fn named<Q>(self, name: &mut impl FnMut(P) -> Q) -> Effect<Q> {
    match self {
      Effect::Write {
        object,
        attr,
        value,
      } => Effect::Write {
        object: name(object),
        attr,
        value: name(value),
      },
      Effect::Mutate { object, stored } => Effect::Mutate {
        object: name(object),
        stored: name(stored),
      },
      Effect::HandOn(places) => Effect::HandOn(name(places)),
      Effect::Call {
        site,
        callee,
        positional,
        keywords,
        unknown,
      } => Effect::Call {
        site,
        callee: callee.named(name),
        positional: positional.into_iter().map(&mut *name).collect(),
        keywords: keywords
          .into_iter()
          .map(|(keyword, places)| (keyword, name(places)))
          .collect(),
        unknown: name(unknown),
      },
    }
  }
}

#[derive(Clone, Debug)]
pub(super) struct Tagged<P> {
  pub effect: Effect<P>,
  /// It may happen at any time from now, not only during the call.
  pub later: bool,
}

#[derive(Debug, Default)]
pub(super) struct Summary {
  pub effects: Vec<Tagged<Held>>,
  /// What the call may return.
  pub returns: Held,
  /// Every place it names; each comes after the one it is a step from.
  pub nodes: Vec<Node>,
}

/// The summary of `def`, a function written in `module`, or `None` if its body does what a
/// summary does not list.
pub(super) fn summarize(module: &Module, def: &FunctionDef) -> Option<Summary> {
  let mut builder = Builder {
    module,
    scopes: Vec::new(),
    next_scope: 0,
    aliases: HashMap::default(),
    items: HashMap::default(),
    effects: Vec::new(),
    returns: Places::new(),
    later: 0,
    grew: false,
    unfinished: false,
  };
  for pass in 0.. {
    if pass == MAX_PASSES {
      return None;
    }
    builder.grew = false;
    builder.effects.clear();
    builder.returns.clear();
    builder.next_scope = 0;
    builder.scopes.clear();
    builder.function_scope(def, true);
    builder.block(&def.body);
    builder.scopes.pop();
    if builder.unfinished {
      return None;
    }
    if !builder.grew {
      break;
    }
  }
  Some(builder.finish())
}

#[derive(Debug, PartialEq, Eq)]
enum ScopeKind {
  Function,
  Class,
  Comprehension,
}

struct Scope<'a> {
  id: usize,
  kind: ScopeKind,
  locals: Vec<&'a str>,
  /// Of the function summarized: its parameters, in [`Root::Param`] order.
  params: Vec<&'a str>,
}

enum Bound {
  Local(usize),
  Free,
}

struct Builder<'a> {
  module: &'a Module,
  scopes: Vec<Scope<'a>>,
  next_scope: usize,
  /// What each local name may hold, by scope and name.
  aliases: HashMap<(usize, String), Places>,
  /// What each list, tuple, set or dict the body makes may hold.
  items: HashMap<u32, Places>,
  effects: Vec<Tagged<Places>>,
  returns: Places,
  /// Greater than zero inside a function defined in the body, which may run at any time.
  later: u32,
  /// What a name or a collection may hold grew in this pass.
  grew: bool,
  unfinished: bool,
}

impl<'a> Builder<'a> {
  fn function_scope(&mut self, def: &'a FunctionDef, summarized: bool) {
    let mut params: Vec<&str> = Vec::new();
    if summarized {
      params = def.params.iter().map(|param| param.name.as_str()).collect();
      // `*args` and `**kwargs` come after the named ones, whether or not there are any.
      params.push(def.vararg.as_deref().unwrap_or(""));
      params.push(def.kwarg.as_deref().unwrap_or(""));
    }
    let mut locals: Vec<&str> = def.locals.iter().map(String::as_str).collect();
    locals.extend(def.vararg.as_deref());
    locals.extend(def.kwarg.as_deref());
    let id = self.next_scope;
    self.next_scope += 1;
    self.scopes.push(Scope {
      id,
      kind: ScopeKind::Function,
      locals,
      params,
    });
    if !summarized {
      // What a function defined here is handed is not known.
      for param in &def.params {
        self.bind(&param.name, [Place::at(Root::Unknown)].into());
      }
      for name in def.vararg.iter().chain(&def.kwarg) {
        self.bind(name, [Place::at(Root::Unknown)].into());
      }
    }
  }

  fn lookup(&self, name: &str) -> Bound {
    let innermost = self.scopes.len() - 1;
    for (depth, scope) in self.scopes.iter().enumerate().rev() {
      // A class body's names are not seen from the functions in it.
      if scope.kind == ScopeKind::Class && depth != innermost {
        continue;
      }
      if scope.locals.contains(&name) {
        return Bound::Local(scope.id);
      }
    }
    Bound::Free
  }

  fn name(&mut self, name: &str) -> Places {
    match self.lookup(name) {
      Bound::Local(scope) => {
        let mut places = self
          .aliases
          .get(&(scope, name.to_string()))
          .cloned()
          .unwrap_or_default();
        if scope == 0
          && let Some(index) = self.scopes[0].params.iter().position(|p| *p == name)
        {
          places.insert(Place::at(Root::Param(index)));
        }
        places
      }
      Bound::Free => [Place::at(Root::Free(name.to_string()))].into(),
    }
  }

  fn bind(&mut self, name: &str, places: Places) {
    match self.lookup(name) {
      Bound::Local(scope) => {
        let held = self.aliases.entry((scope, name.to_string())).or_default();
        let before = held.clone();
        held.extend(places);
        // A name rebound to what it reaches (`node = node.next` in a loop) would hold every
        // path there is: past a few, anything its roots reach.
        if held.len() > MAX_PLACES {
          *held = held
            .iter()
            .map(|place| match place.root {
              Root::New(_) if place.path.is_empty() => place.clone(),
              _ => Place {
                root: place.root.clone(),
                path: vec![Step::Deep],
              },
            })
            .collect();
        }
        if *held != before {
          self.grew = true;
        }
      }
      // A name outside: anything may read it from now on.
      Bound::Free => self.emit(Effect::HandOn(places)),
    }
  }

  fn bind_target(&mut self, target: &AssignTarget, places: Places, augmented: bool) {
    match target {
      AssignTarget::Name(name) => {
        if augmented {
          // `items += more` may change the list in place.
          let held = self.name(name);
          self.mutate(held, places.clone());
        }
        self.bind(name, places);
      }
      // What a starred name holds is a new list of the items, in which they are the same places.
      AssignTarget::Tuple { names, .. } => {
        let each = self.extend(&places, &Step::Item);
        for name in names {
          self.bind(name, each.clone());
        }
      }
      AssignTarget::Attribute { object, attr } => {
        let object = self.expr(*object);
        if augmented {
          let held = self.extend(&object, &Step::Attr(attr.clone()));
          self.mutate(held, places.clone());
        }
        self.write(object, attr, places);
      }
      AssignTarget::Subscript { object, index } => {
        let object = self.expr(*object);
        let slicing = *index;
        let index = self.expr(slicing);
        if augmented {
          let held = self.extend(&object, &Step::Item);
          self.mutate(held, places.clone());
        }
        let mut stored = places;
        // A slice takes what the value holds.
        if matches!(self.module.exprs[slicing], Expr::SliceObject { .. }) {
          stored.extend(self.extend(&stored, &Step::Item));
        }
        stored.extend(index);
        self.mutate(object, stored);
      }
    }
  }

  fn emit(&mut self, effect: Effect<Places>) {
    let later = self.later > 0;
    self.effects.push(Tagged { effect, later });
  }

  /// The lists, tuples, sets and dicts the body made among `places`, and the rest.
  fn split_new(places: Places) -> (Vec<u32>, Places) {
    let mut made = Vec::new();
    let mut rest = Places::new();
    for place in places {
      match place.root {
        Root::New(expr) if place.path.is_empty() => made.push(expr),
        _ => {
          rest.insert(place);
        }
      }
    }
    (made, rest)
  }

  fn store_in(&mut self, made: u32, stored: &Places) {
    let held = self.items.entry(made).or_default();
    let before = held.len();
    held.extend(stored.iter().cloned());
    if held.len() != before {
      self.grew = true;
    }
  }

  fn write(&mut self, object: Places, attr: &str, value: Places) {
    // A collection the body made has no attributes to set.
    let (_, object) = Self::split_new(object);
    if !object.is_empty() || !value.is_empty() {
      self.emit(Effect::Write {
        object,
        attr: attr.to_string(),
        value,
      });
    }
  }

  fn mutate(&mut self, object: Places, stored: Places) {
    let (made, object) = Self::split_new(object);
    for made in made {
      self.store_in(made, &stored);
    }
    if !object.is_empty() {
      self.emit(Effect::Mutate { object, stored });
    }
  }

  fn hand_on(&mut self, places: Places) {
    if !places.is_empty() {
      self.emit(Effect::HandOn(places));
    }
  }

  /// What `places` reach through `step`.
  fn extend(&self, places: &Places, step: &Step) -> Places {
    let mut out = Places::new();
    for place in places {
      // Anything at any depth already includes what is reached from it.
      if place.path.last() == Some(&Step::Deep) {
        out.insert(place.clone());
        continue;
      }
      if let Root::New(made) = place.root
        && place.path.is_empty()
      {
        if *step == Step::Item {
          out.insert(Place {
            root: Root::New(made),
            path: vec![Step::Item],
          });
        }
        // An attribute of a list, tuple, set or dict made here holds nothing of the caller's.
        continue;
      }
      let mut path = place.path.clone();
      path.push(if path.len() < MAX_PATH {
        step.clone()
      } else {
        Step::Deep
      });
      out.insert(Place {
        root: place.root.clone(),
        path,
      });
    }
    out
  }

  /// Something made at `expr` holding what `held` holds.
  fn made(&mut self, expr: ExprId, held: Places) -> Places {
    let made = u32::from(expr.into_raw());
    self.store_in(made, &held);
    self.items.entry(made).or_default();
    [Place::at(Root::New(made))].into()
  }

  fn site(expr: ExprId, kind: SiteKind) -> Site {
    Site {
      expr: u32::from(expr.into_raw()),
      kind,
    }
  }

  /// A call of `callee`; what it returns.
  fn call(
    &mut self,
    site: Site,
    callee: Callee<Places>,
    positional: Vec<Places>,
    keywords: Vec<(String, Places)>,
    unknown: Places,
  ) -> Places {
    // The methods of a list, tuple, set or dict the body made.
    let callee = match callee {
      Callee::Method { receiver, attr } => {
        let (made, receiver) = Self::split_new(receiver);
        let mut stored: Places = positional.iter().flatten().cloned().collect();
        stored.extend(unknown.iter().cloned());
        let mut given = Places::new();
        for made in made {
          if MUTATING_METHODS.contains(&attr.as_str()) {
            self.store_in(made, &stored);
          }
          given.insert(Place {
            root: Root::New(made),
            path: vec![Step::Item],
          });
        }
        if receiver.is_empty() {
          return given;
        }
        Callee::Method { receiver, attr }
      }
      Callee::Implicit { receiver, name } => {
        let (made, receiver) = Self::split_new(receiver);
        let given: Places = made
          .into_iter()
          .map(|made| Place {
            root: Root::New(made),
            path: vec![Step::Item],
          })
          .collect();
        if receiver.is_empty() {
          return given;
        }
        Callee::Implicit { receiver, name }
      }
      callee => callee,
    };
    self.emit(Effect::Call {
      site,
      callee,
      positional,
      keywords,
      unknown,
    });
    [Place::at(Root::Result(site))].into()
  }

  /// The method the syntax runs on what `receiver` holds, with `others` handed to it.
  fn implicit(
    &mut self,
    expr: ExprId,
    kind: SiteKind,
    receiver: Places,
    name: &'static str,
    others: Vec<Places>,
  ) -> Places {
    if receiver.is_empty() {
      return Places::new();
    }
    let site = Self::site(expr, kind);
    self.call(
      site,
      Callee::Implicit { receiver, name },
      others,
      Vec::new(),
      Places::new(),
    )
  }

  /// What going through `iterable` gives, item by item.
  fn iterate(&mut self, expr: ExprId, iterable: Places) -> Places {
    let iterator = self.implicit(
      expr,
      SiteKind::Iter,
      iterable.clone(),
      "__iter__",
      Vec::new(),
    );
    let mut items = self.extend(&iterable, &Step::Item);
    items.extend(self.extend(&iterator, &Step::Item));
    items
  }

  fn block(&mut self, body: &'a [Stmt]) {
    for stmt in body {
      self.stmt(stmt);
    }
  }

  fn match_steps(&mut self, steps: &'a [hir::MatchStep]) {
    for step in steps {
      match step {
        hir::MatchStep::Test(test) => self.condition(*test),
        hir::MatchStep::Do(stmt) => self.stmt(stmt),
        hir::MatchStep::OneOf(alternatives) => {
          for steps in alternatives {
            self.match_steps(steps);
          }
        }
      }
    }
  }

  fn stmt(&mut self, stmt: &'a Stmt) {
    match stmt {
      Stmt::Assign {
        target,
        value,
        augmented,
        ..
      } => {
        let value = self.expr(*value);
        self.bind_target(target, value, *augmented);
      }
      Stmt::FunctionDef(def) => {
        self.nested_function(def);
        self.bind(&def.name, [Place::at(Root::Unknown)].into());
      }
      Stmt::ClassDef(class) => {
        for expr in class.bases.iter().chain(&class.keywords) {
          self.expr(*expr);
        }
        let id = self.next_scope;
        self.next_scope += 1;
        self.scopes.push(Scope {
          id,
          kind: ScopeKind::Class,
          locals: class.locals.iter().map(String::as_str).collect(),
          params: Vec::new(),
        });
        self.block(&class.body);
        self.scopes.pop();
        self.bind(&class.name, [Place::at(Root::Unknown)].into());
        for decorator in &class.decorators {
          self.expr(*decorator);
        }
      }
      Stmt::Return { value } => {
        if let Some(value) = value {
          let value = self.expr(*value);
          if self.later == 0 && self.function_depth() == 1 {
            self.returns.extend(value);
          } else {
            // What a function defined here returns goes to whoever calls it.
            self.hand_on(value);
          }
        }
      }
      Stmt::If { test, body, orelse } | Stmt::While { test, body, orelse } => {
        self.condition(*test);
        self.block(body);
        self.block(orelse);
      }
      Stmt::For {
        target,
        iter,
        body,
        orelse,
      } => {
        let iterable = self.expr(*iter);
        let items = self.iterate(*iter, iterable);
        self.bind_target(target, items, false);
        self.block(body);
        self.block(orelse);
      }
      Stmt::Raise { value, .. } => {
        if let Some(value) = value {
          let value = self.expr(*value);
          self.hand_on(value);
        }
      }
      Stmt::Try {
        body,
        handlers,
        orelse,
        finalbody,
        ..
      } => {
        self.block(body);
        for handler in handlers {
          if let Some(exception) = handler.exception {
            self.expr(exception);
          }
          if let Some(name) = &handler.name {
            self.bind(name, [Place::at(Root::Unknown)].into());
          }
          self.block(&handler.body);
        }
        self.block(orelse);
        self.block(finalbody);
      }
      Stmt::With {
        is_async,
        items,
        body,
        ..
      } => {
        let (enter, exit) = match is_async {
          true => ("__aenter__", "__aexit__"),
          false => ("__enter__", "__exit__"),
        };
        for item in items {
          let context = self.expr(item.context);
          let entered = self.implicit(
            item.context,
            SiteKind::Enter,
            context.clone(),
            enter,
            Vec::new(),
          );
          self.implicit(
            item.context,
            SiteKind::Other,
            context,
            exit,
            Vec::new(),
          );
          if let Some(target) = &item.target {
            self.bind_target(target, entered, false);
          }
        }
        self.block(body);
      }
      Stmt::Match { subject, held, cases } => {
        let subject = self.expr(*subject);
        if let Some(held) = held {
          self.bind(held, subject);
        }
        for case in cases {
          self.match_steps(&case.steps);
          self.block(&case.body);
        }
      }
      Stmt::Break | Stmt::Continue | Stmt::Pass | Stmt::Declare { .. } => {}
      Stmt::Global(_) | Stmt::Nonlocal(_) => {}
      // What an import in the body binds is a module, which a place does not follow.
      Stmt::Import(_) | Stmt::ImportFrom { .. } => self.unfinished = true,
      Stmt::Expr(expr) => {
        self.expr(*expr);
      }
      Stmt::Delete(targets) => {
        for target in targets {
          match target {
            hir::DeleteTarget::Name(id) => {
              // It holds nothing from here on.
              if let Expr::Name(name) = &self.module.exprs[*id] {
                self.bind(name, Places::new());
              }
            }
            hir::DeleteTarget::Attribute(object, attr) => {
              let object = self.expr(*object);
              self.write(object, attr, Places::new());
            }
            hir::DeleteTarget::Item(object, index) => {
              let object = self.expr(*object);
              self.expr(*index);
              self.mutate(object, Places::new());
            }
            hir::DeleteTarget::Slice {
              object,
              start,
              stop,
              step,
            } => {
              let object = self.expr(*object);
              for bound in [start, stop, step].into_iter().flatten() {
                self.expr(*bound);
              }
              self.mutate(object, Places::new());
            }
          }
        }
      }
      Stmt::Unsupported {
        binds,
        mutates,
        reads,
        calls,
        operands,
        ..
      } => self.unsupported(binds, mutates, reads, calls, operands),
    }
  }

  fn function_depth(&self) -> usize {
    self
      .scopes
      .iter()
      .filter(|scope| scope.kind == ScopeKind::Function)
      .count()
  }

  /// Code that is not modelled: it is handed what it reads, and may change what it says it
  /// changes, and call what it calls.
  fn unsupported(
    &mut self,
    binds: &[String],
    mutates: &[String],
    reads: &[String],
    calls: &[String],
    operands: &[String],
  ) {
    let mut read = Places::new();
    for name in reads.iter().chain(operands) {
      read.extend(self.name(name));
    }
    for name in mutates {
      let held = self.name(name);
      self.mutate(held, Places::new());
    }
    self.hand_on(read.clone());
    for name in calls {
      let callee = self.name(name);
      self.emit(Effect::Call {
        // Not a result anything reads.
        site: Site {
          expr: u32::MAX,
          kind: SiteKind::Other,
        },
        callee: Callee::Value(callee),
        positional: Vec::new(),
        keywords: Vec::new(),
        unknown: self.extend(&read, &Step::Item),
      });
    }
    for name in binds {
      self.bind(name, [Place::at(Root::Unknown)].into());
    }
  }

  /// A condition: whether it holds may be asked of the object (`__bool__`).
  fn condition(&mut self, test: ExprId) {
    let value = self.expr(test);
    self.implicit(test, SiteKind::Other, value, "__bool__", Vec::new());
  }

  /// A function or lambda defined in the body: its defaults and decorators are evaluated now;
  /// its body may run at any time.
  fn nested_function(&mut self, def: &'a FunctionDef) {
    for param in &def.params {
      if let Some(default) = param.default {
        self.expr(default);
      }
    }
    for decorator in &def.decorators {
      self.expr(*decorator);
    }
    self.later += 1;
    self.function_scope(def, false);
    self.block(&def.body);
    self.scopes.pop();
    self.later -= 1;
  }

  fn comprehension(&mut self, expr: ExprId, comprehension: &'a Comprehension, now: bool) -> Places {
    let later = comprehension.kind == ComprehensionKind::Generator && !now;
    if later {
      self.later += 1;
    }
    let mut targets: Vec<&str> = Vec::new();
    for clause in &comprehension.clauses {
      match &clause.target {
        AssignTarget::Name(name) => targets.push(name),
        AssignTarget::Tuple { names, .. } => targets.extend(names.iter().map(String::as_str)),
        _ => {}
      }
    }
    let scoped = !comprehension.leaks;
    if scoped {
      let id = self.next_scope;
      self.next_scope += 1;
      self.scopes.push(Scope {
        id,
        kind: ScopeKind::Comprehension,
        locals: targets,
        params: Vec::new(),
      });
    }
    for clause in &comprehension.clauses {
      let iterable = self.expr(clause.iter);
      let items = self.iterate(clause.iter, iterable);
      self.bind_target(&clause.target, items, false);
      for condition in &clause.conditions {
        self.condition(*condition);
      }
    }
    let mut held = self.expr(comprehension.element);
    if let Some(value) = comprehension.value {
      held.extend(self.expr(value));
    }
    if scoped {
      self.scopes.pop();
    }
    if later {
      self.later -= 1;
    }
    self.made(expr, held)
  }

  fn expr(&mut self, id: ExprId) -> Places {
    self.expr_as(id, false)
  }

  /// The places the value of expression `id` may be. `consumed`: a generator expression is
  /// gone through where it is written.
  fn expr_as(&mut self, id: ExprId, consumed: bool) -> Places {
    let module = self.module;
    match &module.exprs[id] {
      Expr::Int(_)
      | Expr::Float(_)
      | Expr::Str(_)
      | Expr::Bytes
      | Expr::Bool(_)
      | Expr::None => Places::new(),
      Expr::Name(name) => self.name(name),
      Expr::Attribute { object, attr } => {
        let object = self.expr(*object);
        let mut found = self.extend(&object, &Step::Attr(attr.clone()));
        if !object.is_empty() {
          let site = Self::site(id, SiteKind::Read);
          let read = Callee::Read {
            receiver: object,
            attr: attr.clone(),
          };
          found.extend(self.call(site, read, Vec::new(), Vec::new(), Places::new()));
        }
        found
      }
      Expr::Call {
        callee,
        args,
        keywords,
      } => self.call_expr(id, *callee, args, keywords, Places::new()),
      Expr::ForwardingCall { call, .. } => {
        // What the function was given beyond its named parameters is handed on.
        let mut extra = self.name_of_param(true);
        extra.extend(self.name_of_param(false));
        let extra = self.extend(&extra, &Step::Item);
        match &module.exprs[*call] {
          Expr::Call {
            callee,
            args,
            keywords,
          } => self.call_expr(*call, *callee, args, keywords, extra),
          _ => self.expr(*call),
        }
      }
      Expr::UnpackingCall { callee, values, .. } => {
        let mut handed = Places::new();
        for value in values {
          handed.extend(self.expr(*value));
        }
        let handed = self.extend(&handed, &Step::Item);
        self.call_expr(id, *callee, &[], &[], handed)
      }
      Expr::Binary { op, lhs, rhs } => {
        let left = self.expr(*lhs);
        let right = self.expr(*rhs);
        let name = binary_method(*op);
        let mut result =
          self.implicit(id, SiteKind::Other, left.clone(), name, vec![right.clone()]);
        let mut held = self.extend(&left, &Step::Item);
        held.extend(self.extend(&right, &Step::Item));
        result.extend(self.made(id, held));
        result
      }
      Expr::Unary { op, operand } => {
        let value = self.expr(*operand);
        match op {
          UnaryOp::Not => {
            self.implicit(id, SiteKind::Other, value, "__bool__", Vec::new());
            Places::new()
          }
          UnaryOp::Neg => self.implicit(id, SiteKind::Other, value, "__neg__", Vec::new()),
          UnaryOp::Pos => self.implicit(id, SiteKind::Other, value, "__pos__", Vec::new()),
          UnaryOp::Invert => self.implicit(id, SiteKind::Other, value, "__invert__", Vec::new()),
        }
      }
      Expr::Compare { lhs, rhs, .. } => {
        let left = self.expr(*lhs);
        let right = self.expr(*rhs);
        self.implicit(
          id,
          SiteKind::Other,
          left.clone(),
          "__eq__",
          vec![right.clone()],
        );
        self.implicit(id, SiteKind::Other, right, "__eq__", vec![left]);
        Places::new()
      }
      Expr::Membership {
        element, container, ..
      } => {
        let element = self.expr(*element);
        let container = self.expr(*container);
        self.implicit(
          id,
          SiteKind::Other,
          container,
          "__contains__",
          vec![element],
        );
        Places::new()
      }
      Expr::BoolOp { lhs, rhs, .. } => {
        let mut value = self.expr(*lhs);
        self.implicit(*lhs, SiteKind::Other, value.clone(), "__bool__", Vec::new());
        value.extend(self.expr(*rhs));
        value
      }
      Expr::IfExp { test, body, orelse } => {
        self.condition(*test);
        let mut value = self.expr(*body);
        value.extend(self.expr(*orelse));
        value
      }
      Expr::List(items) | Expr::Tuple(items) | Expr::Set(items) => {
        let mut held = Places::new();
        for item in items {
          held.extend(self.expr(*item));
        }
        self.made(id, held)
      }
      // What is unpacked into it is held, not what it was unpacked from.
      Expr::UnpackingDisplay { items, .. } => {
        let mut held = Places::new();
        for (item, unpacked) in items {
          let places = self.expr(*item);
          held.extend(match unpacked {
            true => self.extend(&places, &Step::Item),
            false => places,
          });
        }
        self.made(id, held)
      }
      Expr::UnpackingDict(pairs) => {
        let mut held = Places::new();
        for (key, value) in pairs {
          match key {
            Some(key) => {
              held.extend(self.expr(*key));
              held.extend(self.expr(*value));
            }
            None => {
              let places = self.expr(*value);
              held.extend(self.extend(&places, &Step::Item));
            }
          }
        }
        self.made(id, held)
      }
      Expr::Dict(pairs) => {
        let mut held = Places::new();
        for (key, value) in pairs {
          held.extend(self.expr(*key));
          held.extend(self.expr(*value));
        }
        self.made(id, held)
      }
      // A slice is an item read with a `slice` for the index, which holds its bounds.
      Expr::Slice {
        object,
        start,
        stop,
        step,
      } => {
        let object = self.expr(*object);
        for bound in [start, stop, step].into_iter().flatten() {
          self.expr(*bound);
        }
        let mut value = self.implicit(
          id,
          SiteKind::Item,
          object.clone(),
          "__getitem__",
          Vec::new(),
        );
        value.extend(self.extend(&object, &Step::Item));
        value
      }
      // It holds its bounds.
      Expr::SliceObject { start, stop, step } => {
        let mut held = Places::new();
        for bound in [start, stop, step].into_iter().flatten() {
          held.extend(self.expr(*bound));
        }
        self.made(id, held)
      }
      Expr::Subscript { object, index } => {
        let object = self.expr(*object);
        let index = self.expr(*index);
        let mut value = self.implicit(
          id,
          SiteKind::Item,
          object.clone(),
          "__getitem__",
          vec![index],
        );
        value.extend(self.extend(&object, &Step::Item));
        value
      }
      // What a generator or coroutine hands out goes to whoever drives it.
      Expr::Suspend(_, value) => {
        if let Some(value) = value {
          let value = self.expr(*value);
          self.hand_on(value);
        }
        [Place::at(Root::Unknown)].into()
      }
      Expr::Lambda(def) => {
        self.nested_function(def);
        [Place::at(Root::Unknown)].into()
      }
      Expr::Comprehension(comprehension) => self.comprehension(id, comprehension, consumed),
      // A sequence is asked how long it is.
      Expr::HasShape { subject, .. } => {
        let subject = self.expr(*subject);
        self.implicit(id, SiteKind::Other, subject, "__len__", Vec::new());
        Places::new()
      }
      Expr::MatchArg { class, .. } => {
        self.expr(*class);
        Places::new()
      }
      Expr::Named { target, value } => {
        let value = self.expr(*value);
        self.bind(target, value.clone());
        value
      }
      Expr::FString(pieces) => {
        for piece in pieces {
          match piece {
            hir::FStringPiece::Text(_) => {}
            hir::FStringPiece::Value(value) | hir::FStringPiece::Spec { value, .. } => {
              self.expr(*value);
            }
            hir::FStringPiece::Formatted(parts) => {
              for part in parts {
                self.expr(*part);
              }
            }
          }
        }
        Places::new()
      }
      Expr::Opaque { parts, gives_str } => {
        let mut held = Places::new();
        for part in parts {
          let value = self.expr(*part);
          // Formatting asks the object for its text; slicing for its items.
          for name in [
            "__format__",
            "__str__",
            "__repr__",
            "__getitem__",
            "__mod__",
          ] {
            self.implicit(*part, SiteKind::Other, value.clone(), name, Vec::new());
          }
          held.extend(self.extend(&value, &Step::Item));
        }
        if *gives_str {
          Places::new()
        } else {
          self.made(id, held)
        }
      }
      Expr::Unsupported {
        binds,
        reads,
        calls,
        operands,
      } => {
        self.unsupported(binds, &[], reads, calls, operands);
        let mut read = Places::new();
        for name in reads.iter().chain(operands) {
          read.extend(self.name(name));
        }
        let mut value = self.extend(&read, &Step::Item);
        value.insert(Place::at(Root::Unknown));
        value
      }
    }
  }

  /// What the summarized function's `*args` (or `**kwargs`) holds, if it is the function
  /// being written in.
  fn name_of_param(&mut self, star: bool) -> Places {
    if self.function_depth() != 1 {
      return [Place::at(Root::Unknown)].into();
    }
    let params = &self.scopes[0].params;
    let index = params.len() - if star { 2 } else { 1 };
    [Place::at(Root::Param(index))].into()
  }

  fn call_expr(
    &mut self,
    id: ExprId,
    callee: ExprId,
    args: &[ExprId],
    keywords: &[(String, ExprId)],
    unknown: Places,
  ) -> Places {
    let module = self.module;
    let positional: Vec<Places> = args.iter().map(|arg| self.expr_as(*arg, true)).collect();
    let keywords: Vec<(String, Places)> = keywords
      .iter()
      .map(|(name, value)| (name.clone(), self.expr_as(*value, true)))
      .collect();
    let site = Self::site(id, SiteKind::Call);
    let callee = match &module.exprs[callee] {
      Expr::Name(name) if self.is_builtin(name) => {
        return self.builtin(id, name, args, positional, keywords, unknown);
      }
      Expr::Attribute { object, attr } => match &module.exprs[*object] {
        Expr::Call {
          callee: inner,
          args: super_args,
          ..
        } if matches!(&module.exprs[*inner], Expr::Name(name) if name == "super" && self.is_builtin(name)) => {
          match super_args.as_slice() {
            [] if self.function_depth() == 1 && self.later == 0 => Callee::Super {
              class: None,
              receiver: [Place::at(Root::Param(0))].into(),
              attr: attr.clone(),
            },
            [class, receiver] => {
              let class = self.expr(*class);
              let receiver = self.expr(*receiver);
              Callee::Super {
                class: Some(class),
                receiver,
                attr: attr.clone(),
              }
            }
            _ => Callee::Value([Place::at(Root::Unknown)].into()),
          }
        }
        _ => {
          let receiver = self.expr(*object);
          if !receiver.is_empty() {
            // The method is read before it is called: a descriptor may answer.
            let read = Callee::Read {
              receiver: receiver.clone(),
              attr: attr.clone(),
            };
            self.call(
              Self::site(callee, SiteKind::Read),
              read,
              Vec::new(),
              Vec::new(),
              Places::new(),
            );
          }
          Callee::Method {
            receiver,
            attr: attr.clone(),
          }
        }
      },
      _ => Callee::Value(self.expr(callee)),
    };
    self.call(site, callee, positional, keywords, unknown)
  }

  fn is_builtin(&self, name: &str) -> bool {
    matches!(self.lookup(name), Bound::Free)
      && hir::is_builtin(name)
      && !self.module.bound_names.iter().any(|bound| bound == name)
  }

  fn literal_str(&self, expr: Option<&ExprId>) -> Option<&'a str> {
    match &self.module.exprs[*expr?] {
      Expr::Str(text) => Some(text),
      _ => None,
    }
  }

  /// A call of a builtin: what it may do to its arguments, and what it returns.
  fn builtin(
    &mut self,
    id: ExprId,
    name: &str,
    args: &[ExprId],
    positional: Vec<Places>,
    keywords: Vec<(String, Places)>,
    unknown: Places,
  ) -> Places {
    let mut all: Places = positional.iter().flatten().cloned().collect();
    all.extend(
      keywords
        .iter()
        .flat_map(|(_, places)| places.iter().cloned()),
    );
    all.extend(unknown.iter().cloned());
    let first = positional.first().cloned().unwrap_or_default();
    // Methods of the arguments they run.
    let dunder = match name {
      "len" => Some("__len__"),
      "str" | "print" | "format" => Some("__str__"),
      "repr" | "ascii" => Some("__repr__"),
      "hash" => Some("__hash__"),
      "bool" => Some("__bool__"),
      "int" => Some("__int__"),
      "float" => Some("__float__"),
      "abs" => Some("__abs__"),
      "round" => Some("__round__"),
      "next" => Some("__next__"),
      _ => None,
    };
    match name {
      "exec" | "eval" | "compile" | "globals" | "locals" | "__import__" | "reload" => {
        self.unfinished = true;
        Places::new()
      }
      "vars" if positional.is_empty() => {
        self.unfinished = true;
        Places::new()
      }
      // `vars(x)` is what `x` holds; changing it changes `x`.
      "vars" => first,
      "len" | "isinstance" | "issubclass" | "callable" | "str" | "repr" | "ascii" | "hash"
      | "id" | "bool" | "int" | "float" | "abs" | "round" | "format" | "ord" | "chr" | "hex"
      | "oct" | "bin" | "divmod" | "pow" | "bytes" | "complex" | "range" | "print" | "hasattr"
        if keywords
          .iter()
          .all(|(keyword, _)| name == "print" || keyword != "key") =>
      {
        if let Some(dunder) = dunder {
          let receivers = match name {
            "print" => all.clone(),
            _ => first,
          };
          self.implicit(id, SiteKind::Other, receivers, dunder, Vec::new());
        }
        if name == "hasattr"
          && let Some(attr) = self.literal_str(args.get(1))
        {
          let object = positional.first().cloned().unwrap_or_default();
          let site = Self::site(id, SiteKind::Read);
          let read = Callee::Read {
            receiver: object,
            attr: attr.to_string(),
          };
          self.call(site, read, Vec::new(), Vec::new(), Places::new());
        }
        Places::new()
      }
      // `type(x)` is its class.
      "type" if positional.len() == 1 => self.extend(&first, &Step::Attr("__class__".into())),
      "getattr" if self.literal_str(args.get(1)).is_some() => {
        let attr = self.literal_str(args.get(1)).unwrap_or_default();
        let site = Self::site(id, SiteKind::Read);
        let read = Callee::Read {
          receiver: first.clone(),
          attr: attr.to_string(),
        };
        let mut value = self.call(site, read, Vec::new(), Vec::new(), Places::new());
        value.extend(self.extend(&first, &Step::Attr(attr.to_string())));
        value.extend(positional.get(2).cloned().unwrap_or_default());
        value
      }
      "setattr" | "delattr" => {
        let value = positional.get(2).cloned().unwrap_or_default();
        match self.literal_str(args.get(1)) {
          Some(attr) => self.write(first, attr, value),
          None => self.mutate(first, value),
        }
        Places::new()
      }
      // They go through what they are handed, and give something holding its items.
      "iter" | "next" | "list" | "tuple" | "set" | "frozenset" | "sorted" | "reversed"
      | "enumerate" | "zip" | "min" | "max" | "sum" | "any" | "all" | "dict"
        if keywords.is_empty() && unknown.is_empty() =>
      {
        let mut held = Places::new();
        for (index, places) in positional.iter().enumerate() {
          let arg = args.get(index).copied().unwrap_or(id);
          held.extend(self.iterate(arg, places.clone()));
        }
        if let Some(dunder) = dunder {
          self.implicit(id, SiteKind::Other, first, dunder, Vec::new());
        }
        self.made(id, held)
      }
      "super" | "object" | "property" | "staticmethod" | "classmethod" | "open" | "input"
      | "dir" | "help" | "exit" | "quit"
        if name != "super" || positional.is_empty() =>
      {
        Places::new()
      }
      // An exception and the like keeps what it is given; anything else is code not
      // followed, handed the arguments.
      _ => {
        let held = self.extend(&all, &Step::Item);
        if !name
          .chars()
          .next()
          .is_some_and(|first| first.is_ascii_uppercase())
        {
          self.hand_on(all);
        }
        self.made(id, held)
      }
    }
  }

  /// The summary, with what the body made standing for what it holds.
  fn finish(self) -> Summary {
    let items = self.items;
    let expand = |places: Places| -> Places {
      let mut out = Places::new();
      let mut pending: Vec<Place> = places.into_iter().collect();
      let mut seen: BTreeSet<(u32, Vec<Step>)> = BTreeSet::new();
      while let Some(place) = pending.pop() {
        match place.root {
          Root::New(made) => {
            // Only what it holds is anyone else's: an attribute of it is nothing of theirs.
            let rest: Vec<Step> = match place.path.split_first() {
              // A list made here holding one made here: what that holds is inside too.
              None | Some((Step::Inside, _)) => vec![Step::Inside],
              Some((Step::Item, rest)) => rest.to_vec(),
              Some((Step::Deep, _)) => vec![Step::Deep],
              Some((Step::Attr(_), _)) => continue,
            };
            if !seen.insert((made, rest.clone())) {
              continue;
            }
            for held in items.get(&made).into_iter().flatten() {
              let mut held = held.clone();
              for step in &rest {
                // What holds it is never lost sight of; what holds that is the same to the caller.
                if *step == Step::Inside {
                  if held.path.last() != Some(&Step::Inside) {
                    held.path.push(Step::Inside);
                  }
                  continue;
                }
                if matches!(held.path.last(), Some(Step::Deep | Step::Inside)) {
                  break;
                }
                held.path.push(if held.path.len() < MAX_PATH {
                  step.clone()
                } else {
                  Step::Deep
                });
              }
              pending.push(held);
            }
          }
          _ => {
            out.insert(place);
          }
        }
      }
      out
    };
    let mut nodes = Nodes::default();
    let mut hold = |places: Places| nodes.hold(expand(places));
    let effects = self
      .effects
      .into_iter()
      .map(|tagged| Tagged {
        effect: tagged.effect.named(&mut hold),
        later: tagged.later,
      })
      .collect();
    let returns = hold(self.returns);
    Summary {
      effects,
      returns,
      nodes: nodes.list,
    }
  }
}

/// The method a binary operator runs on its left operand.
fn binary_method(op: BinaryOp) -> &'static str {
  super::ops::binary_methods(op).0
}
