//! What unittest does with a test module once it has been imported: for each test method of
//! each class in it built on `unittest.TestCase`, it makes an object of the class, runs `setUp`
//! on it and then the method. The checker does the same once a module has run, so what the
//! tests call is followed with what they give it, as when the project's own code calls it.
//! Without this, `self` in a test method is not known, and neither is anything reached
//! through it: `self.assertSQL(query, ...)` is never followed with the query the test made.

use diagnostics::TextRange;
use hir::ParamKind;
use crate::hash::IndexMap;

use super::call::{Followed, Found};
use super::{MODULE_STATEMENT_BUDGET, TyCheck};
use crate::ty::{ClassId, FuncId, Ty};

/// What [`TyCheck::test_marks`] takes.
pub(super) struct TestMarks {
  classes: Vec<(u32, bool, bool, bool, bool, Vec<String>)>,
  functions: Vec<(bool, bool, bool)>,
}

/// What unittest's loader takes a method's name to begin with to be a test.
const TEST_PREFIX: &str = "test";

/// What `unittest.TestCase.__init__` sets on a test object.
const TEST_CASE_ATTRS: &[&str] = &[
  "_testMethodName",
  "_testMethodDoc",
  "_outcome",
  "_cleanups",
  "_subtest",
  "_type_equality_funcs",
];

impl TyCheck<'_> {
  /// Runs the tests of the classes that module `module` defines and has under a name, each
  /// from the state the module left, as unittest would after importing it.
  pub(super) fn run_tests(&mut self, module: usize) {
    let mut classes: Vec<ClassId> = Vec::new();
    for ty in self.scope.module_variables(module).values() {
      if let Ty::Class { id, .. } = ty
        && !self.classes[*id].skipped
        && self.classes[*id]
          .test_case
          .is_some_and(|(home, _)| home == module)
        && !classes.contains(id)
      {
        classes.push(*id);
      }
    }
    if classes.is_empty() {
      return;
    }
    // What the tests do to the project's classes and functions happens only when they run:
    // the rest of the project is checked as if they had not. Each test starts from the state
    // the module left, which is put back after it; this is what is outside that state.
    let marks = self.test_marks();
    let unbound_before = self.unbound.borrow().clone();
    // A file's tests together get what one of its statements may use.
    self.with_budget(MODULE_STATEMENT_BUDGET, false, |this| {
      this.budget.exhausted = false;
      for class in classes {
        let set_up = this.set_up(class);
        for (name, method) in this.test_methods(class) {
          if this.budget.exhausted {
            return;
          }
          this.run_test(class, &name, method, &set_up);
        }
      }
    });
    self.put_back_marks(marks);
    *self.unbound.borrow_mut() = unbound_before;
  }

  /// What the project's classes and functions are marked as, outside the program state:
  /// changed, handed on, released and the like. What a test does to them happens only when
  /// it runs (see [`TyCheck::run_tests`]), and so does what its definition finds its body
  /// would do: put back with [`TyCheck::put_back_marks`].
  pub(super) fn test_marks(&self) -> TestMarks {
    let classes = self
      .classes
      .iter()
      .map(|info| {
        (
          info.patches,
          info.replaced,
          info.handed_on,
          info.changed_in_project,
          info.opaque,
          info.volatile.clone(),
        )
      })
      .collect();
    let functions = self
      .functions
      .iter()
      .map(|info| (info.replaced, info.altered, info.released))
      .collect();
    TestMarks { classes, functions }
  }

  /// Puts back what [`TyCheck::test_marks`] took. Classes and functions made since keep theirs.
  pub(super) fn put_back_marks(&mut self, marks: TestMarks) {
    for (info, before) in self.classes.iter_mut().zip(marks.classes) {
      (
        info.patches,
        info.replaced,
        info.handed_on,
        info.changed_in_project,
        info.opaque,
        info.volatile,
      ) = before;
    }
    for (info, before) in self.functions.iter_mut().zip(marks.functions) {
      (info.replaced, info.altered, info.released) = before;
    }
  }

  /// The test methods of `class`, by the name unittest finds each under: those whose name
  /// begins with `test` that the class or the classes it certainly inherits from first define
  /// as plain functions.
  fn test_methods(&self, class: ClassId) -> Vec<(String, FuncId)> {
    let mut names: Vec<&String> = Vec::new();
    for owner in &self.classes[class].trusted {
      for name in self.classes[*owner].attrs.keys() {
        if name.starts_with(TEST_PREFIX) && !names.contains(&name) {
          names.push(name);
        }
      }
    }
    names
      .into_iter()
      .filter_map(
        |name| match self.class_attribute_through(class, name, true) {
          Some(Ty::Function { id, .. }) => Some((name.clone(), *id)),
          _ => None,
        },
      )
      .collect()
  }

  /// What `setUp` of `class` leaves, run as unittest runs it, on a new object of the class, from
  /// the state the module left: the same for each of the class's tests, so it is run once for
  /// them all. The object is made by `TestCase.__init__`, which sets what it sets and nothing
  /// else: what the project's classes give the object is not hidden by anything of its own. A
  /// class with bases from outside other than `TestCase` may have set anything.
  fn set_up(&mut self, class: ClassId) -> SetUp {
    let attrs: IndexMap<String, Ty> = TEST_CASE_ATTRS
      .iter()
      .map(|attr| (attr.to_string(), Ty::External))
      .collect();
    let before = self.scope.clone();
    let instance = self.alloc(Ty::Instance {
      class,
      name: self.classes[class].name.clone().into(),
      attrs: attrs.into(),
      partial: !self.classes[class].plainly_outside,
    });
    let set_up = match self.class_attribute_through(class, "setUp", true) {
      Some(Ty::Function { id, .. }) => Some(*id),
      _ => None,
    };
    let Some(set_up) = set_up else {
      let after = std::mem::replace(&mut self.scope, before);
      return SetUp {
        instance,
        after: Some(after),
        failures: Vec::new(),
        may_fail: Vec::new(),
      };
    };
    self.running_test = true;
    self.setting_up = true;
    let (returned, failures, may_fail) =
      self.as_outermost_call(|this| this.run_method(set_up, &instance));
    self.setting_up = false;
    self.running_test = false;
    let after = std::mem::replace(&mut self.scope, before);
    SetUp {
      instance,
      // Not followed, or never returns: no test is run after it.
      after: matches!(returned, Some(ref ty) if *ty != Ty::Never).then_some(after),
      failures,
      may_fail,
    }
  }

  /// Runs test `name` of `class` as unittest does: on the object `setUp` set up, from what it
  /// left. What fails, in `setUp` or the test, is reported at the test, as for a call.
  fn run_test(&mut self, class: ClassId, name: &str, method: FuncId, set_up: &SetUp) {
    let before = self.scope.clone();
    let ran_before = self.imports.ran.len();
    let (mut failures, mut may_fail) = (set_up.failures.clone(), set_up.may_fail.clone());
    if let Some(after) = &set_up.after {
      self.scope = after.clone();
      self.running_test = true;
      let ((), found, may) = self.as_outermost_call(|this| {
        this.run_method(method, &set_up.instance);
      });
      self.running_test = false;
      failures.extend(found);
      may_fail.extend(may);
    }
    self.put_back_scope(before, ran_before);
    // What is wrong whatever the test, the test's own definition already reported.
    let failures = self.not_yet_reported(failures);
    let may_fail = self.not_yet_reported(may_fail);
    if failures.is_empty() && may_fail.is_empty() {
      return;
    }
    let span = self.test_span(class, name, method);
    self.report_followed(
      span,
      failures,
      may_fail,
      &Followed {
        fails: "this test fails",
        may_fail: "this test may fail",
        how: "running it as unittest does, after `setUp`",
      },
    );
  }

  /// Where to report what fails in test `name` of `class`: at the method that defines it, if
  /// this module does, decorated or not; otherwise at the class, which inherits it.
  fn test_span(&self, class: ClassId, name: &str, method: FuncId) -> TextRange {
    let trusted = &self.classes[class].trusted;
    let defined = std::iter::once(method)
      .chain(0..self.functions.len())
      .find(|id| {
        let info = &self.functions[*id];
        info.module == self.current
          && info.def.name == name
          && info.class.is_some_and(|owner| trusted.contains(&owner))
      });
    match (defined, self.classes[class].test_case) {
      (Some(id), _) => self.functions[id].def.name_span,
      (None, Some((_, span))) => span,
      (None, None) => self.def(method).name_span,
    }
  }

  /// `found`, less what this module already reports, itself or as what a call fails by.
  fn not_yet_reported(&self, mut found: Found) -> Found {
    let reported = &self.diagnostics[self.current].items;
    found.retain(|(module, failure)| {
      let file = (*module != self.current).then(|| self.index.paths[*module].clone());
      !reported.iter().any(|done| {
        (file.is_none() && done.span == failure.span && done.rule.problem() == failure.rule.problem())
          || (done.message.ends_with(&failure.message)
            && done
              .labels
              .iter()
              .any(|label| label.span == failure.span && label.file == file))
      })
    });
    found
  }

  /// Calls method `func` on `instance` with nothing else, as unittest calls `setUp` and a
  /// test. What it returns, if it is followed.
  fn run_method(&mut self, func: FuncId, instance: &Ty) -> Option<Ty> {
    let def = self.def(func);
    let (args, extra) = match def.params.split_first() {
      Some((first, rest))
        if first.kind != ParamKind::KeywordOnly && rest.iter().all(|param| param.has_default) =>
      {
        (vec![instance.clone()], Vec::new())
      }
      // `def inner(*args, **kwargs)`, made by a decorator.
      None if def.vararg.is_some() => (Vec::new(), vec![instance.clone()]),
      _ => return None,
    };
    self
      .eval_call(func, args, extra, Vec::new(), Vec::new())
      .map(|(ret, _)| ret)
  }
}

/// What a test class's `setUp` leaves for each of its tests (see [`TyCheck::set_up`]).
pub(super) struct SetUp {
  /// The object the tests run on.
  instance: Ty,
  /// The state it leaves, if it returns: `None` when no test runs after it.
  after: Option<crate::scope::Scope>,
  failures: Found,
  may_fail: Found,
}
