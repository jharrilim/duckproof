//! Lowers `match` (8.6): each `case` to the steps its pattern takes, in order, written with what
//! the checker follows anyway (`==`, `is`, `isinstance`, a read, an unpacking). See
//! [`Stmt::Match`].

use diagnostics::{Ranged, TextRange};
use ruff_python_ast::{self as ast};
use ruff_python_ast::visitor::{self, Visitor};
use crate::binds::walrus_targets;
use crate::{
  AssignTarget, CompareOp, DeleteTarget, Expr, ExprId, MatchCase, MatchStep, Module, Shape, Stmt,
};

/// The builtin classes one positional pattern of which takes the whole object (8.6.4.10).
const TAKES_ITSELF: &[&str] = &[
  "bool", "bytearray", "bytes", "dict", "float", "frozenset", "int", "list", "set", "str", "tuple",
];

/// The builtin functions patterns are written with here.
const ASKED_WITH: &[&str] = &["isinstance", "hasattr", "getattr"];

/// Of the names a module binds at its top level, those patterns would be misread with.
pub(crate) fn rebound_builtins(bound: impl IntoIterator<Item = String>) -> Vec<String> {
  bound
    .into_iter()
    .filter(|name| TAKES_ITSELF.contains(&name.as_str()) || ASKED_WITH.contains(&name.as_str()))
    .collect()
}

/// What a pattern matches against: a name of the program's, or a temporary.
struct Subject {
  name: String,
  at: TextRange,
}

/// The names a pattern gives a value to once all of it has matched, each with that value.
type Captures = Vec<(String, ExprId)>;

impl Module {
  /// `match`; `None` where the module gives one of the builtins it is written with here another
  /// meaning.
  pub(crate) fn match_statement(&mut self, stmt: &ast::StmtMatch) -> Option<Stmt> {
    if self.rebound_builtins.iter().any(|name| ASKED_WITH.contains(&name.as_str())) {
      return None;
    }
    let at = stmt.subject.range();
    let guards = || stmt.cases.iter().filter_map(|case| case.guard.as_deref());
    let guards_call = guards().any(calls_something);
    // Evaluated once. A variable is read again for each pattern, so that what they find of it is
    // found of the variable; unless one of them, or a function a guard calls, may rebind it.
    let read_again = match &*stmt.subject {
      ast::Expr::Name(name) if !(guards_call && self.declares_outer_names) => {
        let name = name.id.as_str();
        let rebound = stmt.cases.iter().any(|case| pattern_names(&case.pattern).iter().any(|bound| bound == name))
          || guards().any(|guard| walrus_targets(guard).iter().any(|bound| bound == name));
        (!rebound).then(|| self.name(name))
      }
      _ => None,
    };
    let subject = self.expr(&stmt.subject);
    let (name, held) = match read_again {
      Some(name) => (name, None),
      None => {
        let temporary = self.temporary();
        if !guards_call {
          self.note_read_as(&temporary, subject);
        }
        (temporary.clone(), Some(temporary))
      }
    };
    let subject_of_patterns = Subject { name, at };
    let mut cases = Vec::new();
    for case in &stmt.cases {
      let mut steps = Vec::new();
      let mut captures = Captures::new();
      self.pattern(&case.pattern, &subject_of_patterns, !guards_call, &mut steps, &mut captures);
      steps.extend(captures.into_iter().map(|(name, value)| MatchStep::Do(assign(name, value))));
      if let Some(guard) = &case.guard {
        steps.push(MatchStep::Test(self.expr(guard)));
      }
      cases.push(MatchCase {
        steps,
        body: self.block(&case.body),
      });
    }
    Some(Stmt::Match { subject, held, cases })
  }

  /// Notes that `temporary` holds what reading the attribute `value` gave.
  fn note_read_as(&mut self, temporary: &str, value: ExprId) {
    if matches!(self.exprs[value], Expr::Attribute { .. }) {
      self.read_as.insert(temporary.to_string(), value);
    }
  }

  fn read(&mut self, subject: &Subject) -> ExprId {
    self.alloc(Expr::Name(subject.name.clone()), subject.at)
  }

  /// `function(args)`, of a builtin.
  fn ask(&mut self, function: &str, args: Vec<ExprId>, at: TextRange) -> ExprId {
    let callee = self.alloc(Expr::Name(function.to_string()), at);
    self.alloc(
      Expr::Call {
        callee,
        args,
        keywords: Vec::new(),
      },
      at,
    )
  }

  /// Holds `value` in a temporary, for a pattern to match against.
  fn hold(&mut self, value: ExprId, at: TextRange, steps: &mut Vec<MatchStep>) -> Subject {
    let name = self.temporary();
    steps.push(MatchStep::Do(assign(name.clone(), value)));
    Subject { name, at }
  }

  /// The steps matching `subject` with `pattern` takes. With `reads_stay`, an attribute read for it
  /// is what the attribute still is in the body, unless the body changes it.
  fn pattern(
    &mut self,
    pattern: &ast::Pattern,
    subject: &Subject,
    reads_stay: bool,
    steps: &mut Vec<MatchStep>,
    captures: &mut Captures,
  ) {
    let at = pattern.range();
    match pattern {
      ast::Pattern::MatchValue(pattern) => {
        let lhs = self.read(subject);
        let rhs = self.expr(&pattern.value);
        steps.push(MatchStep::Test(self.alloc(Expr::Compare { op: CompareOp::Eq, lhs, rhs }, at)));
      }
      ast::Pattern::MatchSingleton(pattern) => {
        let lhs = self.read(subject);
        let value = match pattern.value {
          ast::Singleton::None => Expr::None,
          ast::Singleton::True => Expr::Bool(true),
          ast::Singleton::False => Expr::Bool(false),
        };
        let rhs = self.alloc(value, at);
        steps.push(MatchStep::Test(self.alloc(Expr::Compare { op: CompareOp::Is, lhs, rhs }, at)));
      }
      ast::Pattern::MatchAs(pattern) => {
        if let Some(inner) = &pattern.pattern {
          self.pattern(inner, subject, reads_stay, steps, captures);
        }
        if let Some(name) = &pattern.name {
          let value = self.alloc(Expr::Name(subject.name.clone()), name.range());
          captures.push((self.name(name.as_str()), value));
        }
      }
      // Only in a sequence, which takes it.
      ast::Pattern::MatchStar(_) => {}
      ast::Pattern::MatchOr(pattern) => self.one_of(&pattern.patterns, subject, reads_stay, steps, captures),
      ast::Pattern::MatchSequence(sequence) => {
        self.sequence_pattern(&sequence.patterns, at, subject, reads_stay, steps, captures);
      }
      ast::Pattern::MatchMapping(mapping) => self.mapping_pattern(mapping, subject, reads_stay, steps, captures),
      ast::Pattern::MatchClass(class) => self.class_pattern(class, subject, reads_stay, steps, captures),
    }
  }

  /// `a | b`: each alternative binds the same names, to temporaries until the whole has matched.
  fn one_of(
    &mut self,
    patterns: &[ast::Pattern],
    subject: &Subject,
    reads_stay: bool,
    steps: &mut Vec<MatchStep>,
    captures: &mut Captures,
  ) {
    let mut given: Vec<(String, String)> = Vec::new();
    let mut alternatives = Vec::new();
    for pattern in patterns {
      let mut taken = Vec::new();
      let mut bound = Captures::new();
      self.pattern(pattern, subject, reads_stay, &mut taken, &mut bound);
      for (name, value) in bound {
        let temporary = match given.iter().find(|(given, _)| *given == name) {
          Some((_, temporary)) => temporary.clone(),
          None => {
            let temporary = self.temporary();
            given.push((name, temporary.clone()));
            temporary
          }
        };
        taken.push(MatchStep::Do(assign(temporary, value)));
      }
      alternatives.push(taken);
    }
    steps.push(MatchStep::OneOf(alternatives));
    for (name, temporary) in given {
      let value = self.alloc(Expr::Name(temporary), subject.at);
      captures.push((name, value));
    }
  }

  /// `[a, *b, c]`: a sequence of so many items, unpacked as an assignment would (7.2).
  fn sequence_pattern(
    &mut self,
    patterns: &[ast::Pattern],
    at: TextRange,
    subject: &Subject,
    reads_stay: bool,
    steps: &mut Vec<MatchStep>,
    captures: &mut Captures,
  ) {
    let starred = patterns.iter().position(|pattern| matches!(pattern, ast::Pattern::MatchStar(_)));
    let read = self.read(subject);
    let shape = Shape::Sequence {
      items: patterns.len() - usize::from(starred.is_some()),
      or_more: starred.is_some(),
    };
    steps.push(MatchStep::Test(self.alloc(Expr::HasShape { subject: read, shape }, at)));
    // `_` and `*_` read nothing.
    let ignored = |pattern: &ast::Pattern| match pattern {
      ast::Pattern::MatchAs(pattern) => pattern.name.is_none() && pattern.pattern.is_none(),
      ast::Pattern::MatchStar(pattern) => pattern.name.is_none(),
      _ => false,
    };
    if patterns.iter().all(ignored) {
      return;
    }
    let names: Vec<String> = patterns.iter().map(|_| self.temporary()).collect();
    let value = self.read(subject);
    steps.push(MatchStep::Do(Box::new(Stmt::Assign {
      target: AssignTarget::Tuple {
        names: names.clone(),
        starred,
        span: at,
      },
      value,
      augmented: false,
      annotation: None,
    })));
    for (pattern, name) in patterns.iter().zip(names) {
      let item = Subject {
        name,
        at: pattern.range(),
      };
      match pattern {
        ast::Pattern::MatchStar(star) => {
          if let Some(name) = &star.name {
            let value = self.alloc(Expr::Name(item.name), name.range());
            captures.push((self.name(name.as_str()), value));
          }
        }
        pattern => self.pattern(pattern, &item, reads_stay, steps, captures),
      }
    }
  }

  /// `{"key": a, **rest}`: a mapping that has the keys, whatever else it has.
  fn mapping_pattern(
    &mut self,
    mapping: &ast::PatternMatchMapping,
    subject: &Subject,
    reads_stay: bool,
    steps: &mut Vec<MatchStep>,
    captures: &mut Captures,
  ) {
    let at = mapping.range();
    let read = self.read(subject);
    steps.push(MatchStep::Test(self.alloc(
      Expr::HasShape {
        subject: read,
        shape: Shape::Mapping,
      },
      at,
    )));
    // All the keys are looked for before any value is matched.
    let mut values = Vec::new();
    for (key, pattern) in mapping.keys.iter().zip(&mapping.patterns) {
      let element = self.expr(key);
      let container = self.read(subject);
      let within = Expr::Membership {
        negated: false,
        element,
        container,
      };
      steps.push(MatchStep::Test(self.alloc(within, key.range())));
      let object = self.read(subject);
      let index = self.expr(key);
      let value = self.alloc(Expr::Subscript { object, index }, key.range());
      values.push((self.hold(value, pattern.range(), steps), pattern));
    }
    for (value, pattern) in values {
      self.pattern(pattern, &value, reads_stay, steps, captures);
    }
    // `**rest` is a new dict, of the keys not asked for.
    if let Some(rest) = &mapping.rest {
      let read = self.read(subject);
      let copy = self.alloc(Expr::UnpackingDict(vec![(None, read)]), rest.range());
      let held = self.hold(copy, rest.range(), steps);
      if !mapping.keys.is_empty() {
        let mut taken = Vec::new();
        for key in &mapping.keys {
          taken.push(DeleteTarget::Item(self.read(&held), self.expr(key)));
        }
        steps.push(MatchStep::Do(Box::new(Stmt::Delete(taken))));
      }
      let value = self.read(&held);
      captures.push((self.name(rest.as_str()), value));
    }
  }

  /// `C(a, name=b)`: an instance of `C` with those attributes.
  fn class_pattern(
    &mut self,
    pattern: &ast::PatternMatchClass,
    subject: &Subject,
    reads_stay: bool,
    steps: &mut Vec<MatchStep>,
    captures: &mut Captures,
  ) {
    let at = pattern.range();
    let object = self.read(subject);
    let class = self.expr(&pattern.cls);
    steps.push(MatchStep::Test(self.ask("isinstance", vec![object, class], pattern.cls.range())));
    let positional = &pattern.arguments.patterns;
    let itself = matches!(&*pattern.cls, ast::Expr::Name(name)
      if TAKES_ITSELF.contains(&name.id.as_str()) && !self.rebound_builtins.iter().any(|bound| bound == name.id.as_str()));
    if itself && positional.len() == 1 {
      self.pattern(&positional[0], subject, reads_stay, steps, captures);
    } else {
      for (index, inner) in positional.iter().enumerate() {
        // The attribute's name is what `C.__match_args__` holds there.
        let class = self.expr(&pattern.cls);
        let named = self.alloc(
          Expr::MatchArg {
            class,
            index,
            given: positional.len(),
          },
          at,
        );
        let name = self.hold(named, inner.range(), steps);
        let asked = vec![self.read(subject), self.read(&name)];
        steps.push(MatchStep::Test(self.ask("hasattr", asked, inner.range())));
        let asked = vec![self.read(subject), self.read(&name)];
        let value = self.ask("getattr", asked, inner.range());
        let value = self.hold(value, inner.range(), steps);
        self.pattern(inner, &value, reads_stay, steps, captures);
      }
    }
    for keyword in &pattern.arguments.keywords {
      // As written: Python does not mangle it, even in a class body.
      let name = keyword.attr.as_str().to_string();
      let object = self.read(subject);
      let written = self.alloc(Expr::Str(name.clone()), keyword.attr.range());
      steps.push(MatchStep::Test(self.ask("hasattr", vec![object, written], keyword.range())));
      let object = self.read(subject);
      let value = self.alloc(Expr::Attribute { object, attr: name }, keyword.range());
      let held = self.hold(value, keyword.pattern.range(), steps);
      if reads_stay {
        self.note_read_as(&held.name, value);
      }
      self.pattern(&keyword.pattern, &held, reads_stay, steps, captures);
    }
  }
}

fn assign(name: String, value: ExprId) -> Box<Stmt> {
  Box::new(Stmt::Assign {
    target: AssignTarget::Name(name),
    value,
    augmented: false,
    annotation: None,
  })
}

/// Whether evaluating `expr` calls something, or hands control elsewhere.
fn calls_something(expr: &ast::Expr) -> bool {
  struct Finder(bool);
  impl<'a> Visitor<'a> for Finder {
    fn visit_expr(&mut self, expr: &'a ast::Expr) {
      self.0 |= matches!(
        expr,
        ast::Expr::Call(_) | ast::Expr::Await(_) | ast::Expr::Yield(_) | ast::Expr::YieldFrom(_)
      );
      visitor::walk_expr(self, expr);
    }
  }
  let mut finder = Finder(false);
  finder.visit_expr(expr);
  finder.0
}

/// The names `pattern` binds.
fn pattern_names(pattern: &ast::Pattern) -> Vec<String> {
  struct Finder(Vec<String>);
  impl<'a> Visitor<'a> for Finder {
    fn visit_pattern(&mut self, pattern: &'a ast::Pattern) {
      let name = match pattern {
        ast::Pattern::MatchAs(pattern) => pattern.name.as_ref(),
        ast::Pattern::MatchStar(pattern) => pattern.name.as_ref(),
        ast::Pattern::MatchMapping(pattern) => pattern.rest.as_ref(),
        _ => None,
      };
      self.0.extend(name.map(|name| name.as_str().to_string()));
      visitor::walk_pattern(self, pattern);
    }
  }
  let mut finder = Finder(Vec::new());
  finder.visit_pattern(pattern);
  finder.0
}
