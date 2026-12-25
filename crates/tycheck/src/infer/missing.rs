//! Attributes objects of the standard library's classes, or of what an annotation declares, do not
//! have, by typeshed's stubs, and what the stubs say of those they do.

use super::*;

impl<'m> TyCheck<'m> {
  /// Reports reading `attr` from `object` at `span` when `object` is an object of a class of
  /// the standard library, a builtin value, or a class of the standard library, that its stub
  /// says has no such attribute. Not on a path only Python 2 takes, nor for a name the
  /// project tests for or sets on some object. An error where no version of CPython has it, and a
  /// warning where only the stub says so. Returns what the read gives, if it is reported.
  pub(super) fn report_stub_lacks(&mut self, object: &Ty, attr: &str, span: TextRange) -> Option<Ty> {
    let py2_only = self
      .module
      .names
      .py2_only
      .iter()
      .any(|range| range.contains_range(span));
    // Typeshed leaves out most names that begin with an underscore, which are no part of what a
    // class offers: that a stub lacks one says nothing.
    if py2_only
      || attr.starts_with('_')
      || self.names.probed.contains(attr)
      || self.assigned.not_on_self.contains(attr)
    {
      return None;
    }
    let owner = self.stub_lacks(object, attr)?;
    let message = format!("`{owner}` has no attribute `{attr}`");
    if self.never_has(object, attr) {
      // On some paths only: which are taken is often decided by a test of what the value is
      // (`is_numpy(a)`), as of a key.
      self.relied.missing_for_now = true;
      self.error(Rule::MissingAttribute, message, span);
      self.relied.missing_for_now = false;
      return Some(Ty::Error);
    }
    // The standard library returned it, by its stub.
    if self.is_taken_on_trust(object) && self.only_stubs_declare(object) && self.nothing_has(attr) {
      self.report_nowhere(message, span);
      return Some(Ty::Error);
    }
    self.report(Diagnostic::new(Rule::MaybeMissingAttribute, message, span).with_types_note(STUB_CLASS_NOTE));
    Some(Ty::External)
  }

  /// Whether what is known of `object`, or of one it may be, is only what a stub or an annotation
  /// declares.
  pub(super) fn is_taken_on_trust(&self, object: &Ty) -> bool {
    match object {
      Ty::Union(members) => members.iter().any(|member| self.is_taken_on_trust(member)),
      one => one.undeclared().1 || self.scope.heap.is_declared(one),
    }
  }

  /// Whether `object`, declared to be of its class, can only have been by a stub of the standard
  /// library, and not by an annotation of the project's, or by what a stub says of an object one was
  /// put on: an annotation may be wrong, of an object from anywhere at all. So it is where the project
  /// has none, or none but of plain builtin types, which lead to no object of another class.
  pub(super) fn only_stubs_declare(&self, object: &Ty) -> bool {
    let names = |fact: fn(&hir::NameFacts) -> bool| self.modules.iter().any(|module| fact(&module.names));
    if !names(|names| names.annotates) {
      return true;
    }
    let beyond_builtins = |one: &Ty| match one.undeclared().0 {
      Ty::None => true,
      one => matches!(self.load(one), Ty::StubInstance(stub, _) if !stub.name.starts_with("builtins.")),
    };
    !names(|names| names.annotates_objects)
      && match object.undeclared().0 {
        Ty::Union(members) => members.iter().all(beyond_builtins),
        one => beyond_builtins(one),
      }
  }

  /// Whether nothing there is to be seen has anything under `attr`: no version of CPython, no stub
  /// of the standard library, and no file of the project, where every mention of the name is a read
  /// of it (`obj.attr`). An object declared to be of a class that lacks it fails the read even where
  /// it is of another.
  pub(super) fn nothing_has(&self, attr: &str) -> bool {
    // What the interpreters were found to have leaves such names out.
    if attr.starts_with('_') {
      return false;
    }
    if let Some(known) = self.known_nowhere.borrow().get(attr) {
      return *known;
    }
    let mentioned = |source: &String| crate::stubs::has_word(source, attr, |before| !before.trim_end().ends_with('.'));
    let nowhere = !self.assigned.anywhere.contains(attr)
      && !self.sources.iter().any(mentioned)
      && !crate::stubs::mentions(attr);
    self.known_nowhere.borrow_mut().insert(attr.to_string(), nowhere);
    nowhere
  }

  /// Reports a read of an attribute that nothing has (see [`TyCheck::nothing_has`]).
  pub(super) fn report_nowhere(&mut self, message: String, span: TextRange) {
    self.relied.whatever_it_is = true;
    self.relied.missing_for_now = true;
    self.report(Diagnostic::new(Rule::MissingAttribute, message, span).with_note("nothing else has one of that name either"));
    self.relied.missing_for_now = false;
    self.relied.whatever_it_is = false;
  }

  /// Whether a read of an attribute that is not there is of no account here: something catches what it
  /// raises, or the code is only gone through for something else. So it is for a call: what the
  /// object is there is the caller's doing, and the read may be on a path taken only for others
  /// (`if node.kind == DOCUMENT: node.ids`), where what tells them apart is no longer known.
  pub(super) fn passes_over_missing(&self) -> bool {
    self.quiet > 0
      || self.following.depth > 0
      || self.speculating > 0
      || self.raising.catching.iter().any(|frame| frame.catches.catches(Rule::MissingAttribute))
  }

  /// Keeps a read of `attr` at `span` from an object of `class` (see `Analysis::read_of_tested`).
  pub(super) fn note_read_of(&mut self, class: usize, attr: &str, span: TextRange) {
    if !self.passes_over_missing() && !self.assigned.class_reassigned {
      let read = (self.current, attr.to_string(), span);
      self.names.read_of_tested.entry(class).or_default().insert(read);
    }
  }

  /// Reports reading `attr` at `span` from `object`, of which nothing is known but its class: one
  /// whose contents were given up on, or a name that holds what `isinstance` found to be of a class on
  /// this path. A class of the standard library that lacks it is reported here, if everything does;
  /// what is read of one of the project's is kept for `type::unset-attribute`, which knows what its
  /// objects are given once everything has run.
  pub(super) fn report_tested_lacks(&mut self, object: ExprId, object_ty: &Ty, attr: &str, span: TextRange) -> Option<Ty> {
    if let Expr::Name(name) = &self.module.exprs[object]
      && self.scope.is_guarded(name, attr)
    {
      return None;
    }
    // One of a class of the project's all the same, though what it holds was given up on. Not one
    // only declared to be: an annotation may be wrong.
    if let Some(class) = object_ty.instance_class()
      && !is_dunder(attr)
      && !self.is_own_object(object)
      && !self.is_taken_on_trust(object_ty)
      && self.only_forgotten(object_ty, attr)
    {
      self.note_read_of(class, attr, span);
      return None;
    }
    let Expr::Name(name) = &self.module.exprs[object] else {
      return None;
    };
    if *object_ty.undeclared().0 != Ty::External || is_dunder(attr) || self.assigned.class_reassigned {
      return None;
    }
    let tested = self.scope.stub_test(name).cloned();
    if let Some(TestedClass::Library(stub)) = &tested {
      let tested = Ty::StubInstance(stub.clone(), Vec::new()).declared();
      if !self.names.probed.contains(attr)
        && let Some(owner) = self.stub_lacks(&tested, attr)
        && self.nothing_has(attr)
      {
        self.report_nowhere(format!("`{owner}` has no attribute `{attr}`"), span);
        return Some(Ty::Error);
      }
      return None;
    }
    if self.passes_over_missing() {
      return None;
    }
    let read = (self.current, attr.to_string(), span);
    let found = self.scope.class_tests(name).iter().filter(|(_, truth)| *truth);
    let found: Vec<usize> = found.map(|(class, _)| *class).collect();
    match (found.as_slice(), tested) {
      ([class], None) => {
        self.names.read_of_tested.entry(*class).or_default().insert(read);
      }
      ([], Some(TestedClass::Later(class))) => {
        self.names.read_of_named.entry((self.current, class)).or_default().insert(read);
      }
      _ => {}
    }
    None
  }

  /// Whether `object`, which its stub says lacks `attr` (see [`TyCheck::stub_lacks`]), does under
  /// every version of CPython. Not one only declared to be of its class, by a stub or an
  /// annotation: that is no word on what it is.
  pub(super) fn never_has(&self, object: &Ty, attr: &str) -> bool {
    if object.undeclared().1 || self.scope.heap.is_declared(object) {
      return false;
    }
    let held = self.load(object);
    let class = match &held {
      Ty::Union(members) => return members.iter().all(|member| self.never_has(member, attr)),
      Ty::Dict { .. } if let Some(class) = self.dict_class(object) => match class {
        Some(Ty::Stub(stub)) => stub.name.to_string(),
        _ => return false,
      },
      Ty::StubInstance(stub, _) => stub.name.to_string(),
      Ty::Stub(stub) => {
        return !self.given_unseen.stubs.contains(&*stub.name)
          && self.stdlib.class_never_has(&stub.name, attr)
          && self.stdlib.class_never_has("builtins.type", attr);
      }
      Ty::Str(_) | Ty::StrAround(_) => "builtins.str".to_string(),
      Ty::Int(_) => "builtins.int".to_string(),
      Ty::Float(_) => "builtins.float".to_string(),
      Ty::Bool(_) => "builtins.bool".to_string(),
      Ty::List(_, _) => "builtins.list".to_string(),
      Ty::Set(kind, ..) => format!("builtins.{}", kind.name()),
      Ty::Dict { .. } => "builtins.dict".to_string(),
      Ty::Tuple(_) | Ty::TupleOf(_) => "builtins.tuple".to_string(),
      _ => return false,
    };
    !self.given_unseen.stubs.contains(&class) && self.stdlib.class_never_has(&class, attr)
  }

  /// Whether `object` is the first parameter of a method whose body is being gone through, or that
  /// of one around it (`self`). What it lacks is for `type::unset-attribute` to say, which knows
  /// of classes written to be completed by others.
  pub(super) fn is_own_object(&self, object: ExprId) -> bool {
    let Expr::Name(name) = &self.module.exprs[object] else {
      return false;
    };
    self.fn_stack.iter().filter_map(|ctx| ctx.func).any(|id| {
      self.functions[id].class.is_some() && self.def(id).params.first().is_some_and(|first| first.name == *name)
    })
  }

  /// Reports reading `attr` from `object` at `span`, when `object` is declared to be of a class of
  /// the project and nothing in the project gives an object of it, or of a class that inherits
  /// from it, such an attribute.
  pub(super) fn report_declared_lacks(&mut self, object: &Ty, attr: &str, span: TextRange) -> bool {
    if !self.scope.heap.is_declared(object)
      || is_dunder(attr)
      || self.names.probed.contains(attr)
      || self.assigned.not_on_self.contains(attr)
    {
      return false;
    }
    let Ty::Instance { class, name, attrs, .. } = self.load(object) else {
      return false;
    };
    if attrs.contains_key(attr)
      || !self.reads_plainly(class)
      || self.classes[class].set_by_name
      || self.classes.iter().enumerate().any(|(id, info)| {
        info.mro.contains(&class)
          && (self.is_opaque(id)
            || self.class_attribute(id, attr).is_some()
            || self.set_in_a_method(id, attr)
            || self.sets_by_name_in_a_method(id)
            || info.mro.iter().any(|base| self.classes[*base].declared.contains_key(attr)))
      })
    {
      return false;
    }
    self.report(
      Diagnostic::new(
        Rule::MaybeMissingAttribute,
        format!("`{name}` has no attribute `{attr}`"),
        span,
      )
      .with_types_note(self.declared_note()),
    );
    true
  }

  /// The type, as shown, of `object` when it is an object of a class of the standard library
  /// (a builtin value included) or such a class, and its stub says it has no attribute `attr`.
  /// Whether `object`, the base of every class, lacks `attr`, as its stub says.
  pub(super) fn object_lacks(&self, attr: &str) -> bool {
    let Some(crate::stubs::StubItem::Class { source, class, .. }) = self.stdlib.class_named("builtins", "object") else {
      return false;
    };
    !UNLISTED_SPECIAL.contains(&attr)
      && matches!(
        self.stdlib.instance_member(&source, class, attr),
        crate::stubs::InstanceMember::Missing
      )
  }

  pub(super) fn stub_lacks(&self, object: &Ty, attr: &str) -> Option<String> {
    let (object, declared) = object.undeclared();
    let held = self.load(object);
    let builtin = |name: &str| -> Option<String> {
      // What the type has on Python 2, which typeshed's stubs do not describe.
      if PY2_METHODS
        .iter()
        .any(|(owner, method)| *owner == name && *method == attr)
      {
        return None;
      }
      let crate::stubs::StubItem::Class { source, class, .. } =
        self.stdlib.class_named("builtins", name)?
      else {
        return None;
      };
      matches!(
        self.stdlib.instance_member(&source, class, attr),
        crate::stubs::InstanceMember::Missing
      )
      .then(|| name.to_string())
    };
    match &held {
      // A dict of a class built on `dict`: what that class's stub has.
      Ty::Dict { .. } if let Some(class) = self.dict_class(object) => {
        let Ty::Stub(stub) = class? else {
          return None;
        };
        let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
          return None;
        };
        matches!(
          self.stdlib.instance_member(source, class, attr),
          crate::stubs::InstanceMember::Missing
        )
        .then(|| stub.name.to_string())
      }
      // Declared by a stub to be of a class its module has subclasses of, it may be of one.
      Ty::StubInstance(stub, _) if declared && self.stdlib.subclassed(stub.id) => None,
      Ty::StubInstance(stub, _) => {
        let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
          return None;
        };
        matches!(
          self.stdlib.instance_member(source, class, attr),
          crate::stubs::InstanceMember::Missing
        )
        .then(|| stub.name.to_string())
      }
      // A class: what its objects have, and what every class has from `type`.
      Ty::Stub(stub) => {
        let crate::stubs::StubItem::Class {
          source, class, ..
        } = &*self.stdlib.get(stub.id)
        else {
          return None;
        };
        let missing = self.stdlib.makes_instances_of(stub.id)
          && matches!(
            self.stdlib.instance_member(source, class, attr),
            crate::stubs::InstanceMember::Missing
          )
          && builtin("type").is_some();
        missing.then(|| format!("type[{}]", stub.name))
      }
      Ty::Str(_) | Ty::StrAround(_) => builtin("str"),
      Ty::Int(_) => builtin("int"),
      Ty::Float(_) => builtin("float"),
      // A comparison is taken to give a `bool`, though `__eq__` and the like may give
      // anything (`Model.name == "x"` builds a query): only `True` and `False` are certain.
      Ty::Bool(Some(_)) => builtin("bool"),
      Ty::List(_, _) => builtin("list"),
      Ty::Set(kind, ..) => builtin(kind.name()),
      Ty::Dict { .. } => builtin("dict"),
      Ty::Tuple(_) | Ty::TupleOf(_) => builtin("tuple"),
      // Lacking it whichever the object is (`"r" | "w"`, `int | str`). Not when it may be
      // something an annotation says: a test that would have ruled that out (`isinstance`)
      // keeps it, as annotations are not enforced.
      Ty::Union(members) => {
        let mut owners: Vec<String> = Vec::new();
        for member in members {
          if member.undeclared().1 {
            return None;
          }
          let owner = self.stub_lacks(member, attr)?;
          if !owners.contains(&owner) {
            owners.push(owner);
          }
        }
        Some(owners.join(" | "))
      }
      _ => None,
    }
  }

  /// What reading `attr` from an object of the stub class `stub` gives.
  pub(super) fn stub_instance_attribute(&self, stub: &crate::ty::StubRef, arguments: &[Ty], attr: &str) -> Ty {
    let crate::stubs::StubItem::Class { source, class, .. } = &*self.stdlib.get(stub.id) else {
      return Ty::External;
    };
    let (member, owner) = self.stdlib.instance_member_at(source, class, attr);
    let receiver = Ty::StubInstance(stub.clone(), arguments.to_vec());
    let bindings = || {
      let lineage = self.stdlib.lineage(source, class);
      self.stub_bindings(&lineage, owner, arguments, 0)
    };
    match member {
      crate::stubs::InstanceMember::Method(crate::stubs::StubItem::Function {
        name,
        source,
        signatures,
        skips_first,
        ..
      }) => self.stdlib.value(crate::stubs::StubItem::Function {
        name,
        source,
        signatures,
        skips_first,
        bindings: bindings(),
        receiver: Some(receiver),
      }),
      crate::stubs::InstanceMember::Declared { source, annotation } => self
        .stub_type(&source, annotation, Some(&receiver), &bindings())
        .declared_deep(),
      _ => Ty::External,
    }
  }

  /// What the type variables of class `index` of `lineage` stand for, for an object of its
  /// first class whose own stand for `arguments`: what each base on the way gives them.
  pub(super) fn stub_bindings(
    &self,
    lineage: &crate::stubs::Lineage,
    index: usize,
    arguments: &[Ty],
    depth: u32,
  ) -> Vec<(String, Ty)> {
    let Some(class) = lineage.classes.get(index) else {
      return Vec::new();
    };
    let given: Vec<Ty> = match &class.via {
      Some((below, written)) if depth < 16 => {
        let source = &lineage.classes[*below].source;
        let known = self.stub_bindings(lineage, *below, arguments, depth + 1);
        written
          .iter()
          .map(|argument| {
            let expanded = self.stdlib.expand(source, argument);
            self.stub_type_of(source, &expanded, None, &known)
          })
          .collect()
      }
      Some(_) => Vec::new(),
      None if index == 0 => arguments.to_vec(),
      None => Vec::new(),
    };
    class
      .params
      .iter()
      .zip(given.into_iter().chain(std::iter::repeat(Ty::External)))
      .filter(|(param, _)| !param.is_empty())
      .map(|(param, ty)| (param.clone(), ty))
      .collect()
  }

  /// What iterating over `object`, an object of a stub class, gives, as its stub's
  /// `__iter__` and the iterator's `__next__` declare: `Unknown` when they do not say.
  pub(super) fn stub_elements(
    &self,
    stub: &crate::ty::StubRef,
    arguments: &[Ty],
    depth: u32,
  ) -> Ty {
    let iterator = self.stub_method_returns(stub, arguments, "__iter__");
    match iterator.undeclared().0 {
      Ty::Iterable(element) | Ty::Iterator(element) => (**element).clone(),
      Ty::StubInstance(next, next_arguments) if depth < 2 => {
        match self
          .stub_method_returns(next, next_arguments, "__next__")
          .undeclared()
          .0
        {
          // Its own iterator: what it gives is what `__next__` says.
          Ty::External => self.stub_elements(next, next_arguments, depth + 1),
          element => element.clone(),
        }
      }
      _ => Ty::External,
    }
  }

  /// What calling method `method` of an object of a stub class with nothing more returns,
  /// when it has one signature that declares it.
  pub(super) fn stub_method_returns(
    &self,
    stub: &crate::ty::StubRef,
    arguments: &[Ty],
    method: &str,
  ) -> Ty {
    let Ty::Stub(bound) = self.stub_instance_attribute(stub, arguments, method) else {
      return Ty::External;
    };
    let crate::stubs::StubItem::Function {
      signatures,
      source,
      receiver,
      bindings,
      ..
    } = &*self.stdlib.get(bound.id)
    else {
      return Ty::External;
    };
    match signatures.as_slice() {
      [only] => only.returns.as_ref().map_or(Ty::External, |annotation| {
        self.stub_type(source, annotation, receiver.as_ref(), bindings)
      }),
      _ => Ty::External,
    }
  }

  /// The type annotation `annotation` in stub module `source` declares, as a value: a class
  /// of the standard library gives an object of it, read through what its stub says. `Self`
  /// is `receiver`, and a type variable what `bindings` says it stands for.
  pub(super) fn stub_type(
    &self,
    source: &str,
    annotation: &'static Annotation,
    receiver: Option<&Ty>,
    bindings: &[(String, Ty)],
  ) -> Ty {
    let expanded = self.stdlib.parameter(source, annotation);
    self.stub_type_of(source, &expanded.0, receiver, bindings)
  }

  pub(super) fn stub_type_of(
    &self,
    source: &str,
    annotation: &Annotation,
    receiver: Option<&Ty>,
    bindings: &[(String, Ty)],
  ) -> Ty {
    let each = |argument: &Annotation| self.stub_type_of(source, argument, receiver, bindings);
    match annotation {
      Annotation::Union(members) => Ty::union(members.iter().map(each)),
      Annotation::Name(name) | Annotation::Generic(name, _) if name == "Self" => {
        receiver.cloned().unwrap_or(Ty::External)
      }
      Annotation::Name(name) => {
        if let Some((_, bound)) = bindings.iter().find(|(param, _)| param == name) {
          return bound.clone();
        }
        let read = self.resolve_at(None, annotation);
        if read != Ty::External {
          return read;
        }
        self.stub_class_object(source, name, Vec::new())
      }
      Annotation::Qualified(name) => {
        let read = self.resolve_at(None, annotation);
        if read != Ty::External {
          return read;
        }
        self.stub_class_object(source, name, Vec::new())
      }
      Annotation::Generic(name, arguments) => {
        if let Some(read) = self.resolve_generic(name, arguments, &each) {
          return read;
        }
        self.stub_class_object(source, name, arguments.iter().map(each).collect())
      }
      other => self.resolve_at(None, other),
    }
  }

  /// An object of the stub class `name` means in stub module `source`, its type variables
  /// standing for `arguments`.
  pub(super) fn stub_class_object(&self, source: &str, name: &str, arguments: Vec<Ty>) -> Ty {
    // `object`, `type` and `Any` say nothing of what the value has.
    if matches!(hir::last(name), "object" | "type" | "Any") {
      return Ty::External;
    }
    match self.stdlib.class_named(source, name) {
      Some(item) => match self.stdlib.value(item) {
        Ty::Stub(stub) => Ty::StubInstance(stub, arguments),
        _ => Ty::External,
      },
      None => Ty::External,
    }
  }
}
