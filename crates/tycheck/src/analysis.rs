//! What checking a project found, for other checks to read.
//!
//! [`Project::analyze`] infers everything; the [`Analysis`] it gives is how anything outside this
//! crate sees the result. It can be read and not changed, and it answers in terms of Python (what
//! a class's objects may be given, what a method reads from `self`) rather than by how inference
//! keeps track of it, which is free to change.

use crate::ty::{Accessor, DescriptorKind};
use diagnostics::{DiagnosticBundle, TextRange};
use hir::{FirstParamUse, Module};

use crate::hash::{HashMap, HashSet};
use crate::hash::IndexMap;
use crate::infer::{ClassInfo, FuncInfo, IMPLICIT_CLASS_METHODS, TyCheck};
use crate::project::ProjectIndex;
use crate::{ClassId, FuncId, PythonVersion, Signature, SourceFile, Ty};

/// The files of a project, parsed and lowered.
pub struct Project {
  modules: Vec<Module>,
  /// The text of each.
  sources: Vec<String>,
  /// What is wrong with the syntax of each.
  syntax: Vec<DiagnosticBundle>,
  index: ProjectIndex,
  python: PythonVersion,
}

/// What was inferred of one file.
pub struct Inferred {
  /// Syntax errors, and what inference found.
  pub findings: DiagnosticBundle,
  /// Types of the module-level bindings, in definition order.
  pub globals: IndexMap<String, Ty>,
  /// Inferred signature of every function and method, in source order.
  pub signatures: Vec<Signature>,
}

impl Project {
  /// Parses and lowers `files`, whose code is to run on version `python` of Python.
  pub fn read(files: &[SourceFile<'_>], python: PythonVersion) -> Self {
    let paths: Vec<&str> = files.iter().map(|file| file.path).collect();
    let index = ProjectIndex::new(&paths);
    let (mut modules, mut syntax): (Vec<_>, Vec<_>) =
      files.iter().map(|file| hir::lower(file.source)).unzip();
    // Python 2 code: all of it when the code is to run on Python 2, and otherwise the Python 2
    // files and the other modules of the package directory each is in, which run with it (not
    // the packages around it or beside it: a Python 3 library may keep a Python 2 shim, or a
    // legacy tool, in a corner). Its imports that do not say they are relative may be. It runs
    // on Python 2, whose standard library is not the one typeshed's stubs describe: nothing
    // that rests on them is said, as of a branch only Python 2 takes.
    let package = |id: usize| {
      let name = index.name(id);
      match name.rsplit_once('.') {
        Some((package, _)) if !index.is_package(id) => package,
        _ => name,
      }
    };
    let python2_packages: crate::hash::HashSet<&str> = (0..modules.len())
      .filter(|&id| modules[id].python2)
      .map(package)
      .collect();
    for (id, file) in files.iter().enumerate() {
      if python.0 < 3 || python2_packages.contains(package(id)) {
        // In a file that is Python 3 as well, `import json` beside a `json.py` is taken to
        // mean the standard library's: the file may be one that runs on Python 3.
        let own = python.0 < 3 || modules[id].python2;
        let is_sibling = |name: &str| {
          index.has_sibling(id, name) && (own || crate::stubs::module_versions(name).is_none())
        };
        if modules[id]
          .imports
          .iter()
          .any(|import| import.level == 0 && import_names_sibling(import, &is_sibling))
        {
          (modules[id], syntax[id]) = hir::lower_with_siblings(file.source, &is_sibling);
        }
        let whole_file = diagnostics::TextRange::up_to(diagnostics::TextSize::of(file.source));
        modules[id].names.py2_only.push(whole_file);
      }
    }

    // `sys.modules["app"]` in `app.py` is `sys.modules[__name__]`. A lookup written out that
    // names any module of the project reaches it, as `sys.modules` used any other way reaches
    // any (see `NameFacts::sys_modules_keys`).
    for (id, module) in modules.iter_mut().enumerate() {
      if module
        .names
        .sys_modules_keys
        .iter()
        .any(|key| key == index.name(id))
      {
        module.names.binds_unseen = true;
      }
      if module.names.sys_modules_keys.iter().any(|key| index.module(key).is_some()) {
        module.names.reaches_sys_modules = true;
        module.names.sets_module_attributes |= module.names.writes_through_sys_modules_anywhere;
        module.names.writes_through_sys_modules = module.names.writes_through_sys_modules_if_reached;
      }
    }
    // `sys.modules["app.main"] = object`: importing `app.main` gives the object, whose attributes are
    // not those the module binds.
    let replaced: Vec<usize> = modules
      .iter()
      .flat_map(|module| module.names.sys_modules_replaced.iter().filter_map(|key| index.module(key)))
      .collect();
    for id in replaced {
      modules[id].names.sets_module_attributes = true;
      modules[id].names.sets_attributes_by_name = true;
    }
    // `setattr(self.model, name, value)`: a module of the project may be what the attribute holds, and be
    // given the name, where any file uses one as a value.
    let used_as_value = (0..modules.len()).any(|id| {
      let last = index.name(id).rsplit('.').next().unwrap_or_default();
      modules.iter().any(|module| {
        let used = |name: &str| module.modules_as_values.binary_search_by(|value| value.as_str().cmp(name)).is_ok();
        used("*") || used(last)
      })
    });
    for module in modules.iter_mut().filter(|module| used_as_value && module.names.sets_attributes_on_held) {
      module.names.sets_module_attributes = true;
      module.names.sets_attributes_by_name = true;
      module.only_read.clear();
      module.bound_once.clear();
    }
    Self {
      modules,
      sources: files.iter().map(|file| file.source.to_string()).collect(),
      syntax,
      index,
      python,
    }
  }

  /// The files, in the order given. A module is known by its place here.
  pub fn modules(&self) -> &[Module] {
    &self.modules
  }

  /// Type checks the files together, following the imports between them. There must be one.
  pub fn analyze(&self) -> Analysis<'_> {
    let mut checked = TyCheck::new(&self.modules, &self.index);
    checked.python = self.python;
    checked.sources = &self.sources;
    checked.infer();
    let mut methods = vec![Vec::new(); checked.classes.len()];
    for (id, function) in checked.functions.iter().enumerate() {
      if let Some(class) = function.class {
        methods[class].push(id);
      }
    }
    // A class is made again when its module runs again: what inherits from one it made inherits from
    // each, as in Python there is the one.
    let mut made: HashMap<(usize, &str), Vec<ClassId>> = HashMap::default();
    for (id, class) in checked.classes.iter().enumerate() {
      made.entry((class.module, class.name.as_str())).or_default().push(id);
    }
    let mut subclasses = vec![Vec::new(); checked.classes.len()];
    for (id, class) in checked.classes.iter().enumerate() {
      for base in &class.mro {
        let base = &checked.classes[*base];
        for same in &made[&(base.module, base.name.as_str())] {
          if subclasses[*same].last() != Some(&id) {
            subclasses[*same].push(id);
          }
        }
      }
    }
    Analysis {
      project: self,
      checked,
      methods,
      subclasses,
    }
  }
}

/// What checking a project found.
pub struct Analysis<'p> {
  project: &'p Project,
  checked: TyCheck<'p>,
  /// The functions defined directly in each class's body.
  methods: Vec<Vec<FuncId>>,
  /// The classes that have each class, or one its statement made again, in their MRO, itself included.
  subclasses: Vec<Vec<ClassId>>,
}

impl<'p> Analysis<'p> {
  pub fn modules(&self) -> &'p [Module] {
    self.project.modules()
  }

  /// Every class the project makes.
  pub fn classes(&self) -> impl Iterator<Item = Class<'_>> {
    (0..self.checked.classes.len()).map(|id| self.class(id))
  }

  pub fn class(&self, id: ClassId) -> Class<'_> {
    Class {
      id,
      info: &self.checked.classes[id],
      analysis: self,
    }
  }

  /// Every function and method the project defines.
  pub fn functions(&self) -> impl Iterator<Item = Function<'_>> {
    (0..self.checked.functions.len()).map(|id| self.function(id))
  }

  pub fn function(&self, id: FuncId) -> Function<'_> {
    Function {
      id,
      info: &self.checked.functions[id],
      analysis: self,
    }
  }

  /// The classes the project makes an object of by calling them by name (`Load(field)`).
  pub fn classes_called(&self) -> std::collections::HashSet<ClassId> {
    let mut called = std::collections::HashSet::new();
    for (id, module) in self.modules().iter().enumerate() {
      let names: HashSet<&String> = module
        .exprs
        .iter()
        .filter_map(|(_, expr)| match expr {
          hir::Expr::Call { callee, .. } => match &module.exprs[*callee] {
            hir::Expr::Name(name) => Some(name),
            _ => None,
          },
          _ => None,
        })
        .collect();
      for name in names {
        if !module.nested_bound_names.contains(name)
          && let Some(Ty::Class { id, .. }) = self.checked.held_by_module(id, name)
        {
          called.insert(id);
        }
      }
    }
    called
  }

  /// Whether the project sets `attr` on something other than `self`, anywhere: any object may
  /// have been given it.
  pub fn sets_on_others(&self, attr: &str) -> bool {
    self.checked.assigned.not_on_self.contains(attr)
  }

  /// Whether the program was found to run the read of an attribute of `self` at `range` (its name),
  /// in a method of `module`, on an object that had it, or on one of a class not known.
  pub fn answered_on_self(&self, module: usize, range: TextRange) -> bool {
    self.checked.answered_on_self.contains(&(module, range.end()))
  }

  /// Where attributes are read from a name that `isinstance` found, on the path there, to hold an
  /// object of `class`: the module, the name read and where. Of nothing else is the object known to
  /// be, and nothing there catches `AttributeError`.
  pub fn read_of_tested(&self, class: ClassId) -> impl Iterator<Item = (usize, &str, TextRange)> {
    let info = &self.checked.classes[class];
    let named = self.checked.names.read_of_named.get(&(info.module, info.name.clone()));
    let reads = self.checked.names.read_of_tested.get(&class);
    let named = named.filter(|_| info.made_once && !info.checks_instances);
    reads.into_iter().chain(named).flatten().map(|(module, attr, range)| (*module, attr.as_str(), *range))
  }

  /// Whether the project itself gives an object of `class` attributes under names that are not
  /// known, or gives something one named `attr` by a name worked out. An object only handed to code
  /// outside the project is not counted: nothing says that code sets any.
  pub fn given_by_name(&self, class: ClassId, attr: &str) -> bool {
    self.checked.given_unseen.classes.contains(&class)
      || self.checked.given_unseen.names_worked_out.contains(attr)
  }

  /// Whether the project uses `setattr` in a way whose object is not seen (handed on as a value, or
  /// called with `*args`): any object may be given attributes there.
  pub fn sets_by_name_unseen(&self) -> bool {
    self.modules().iter().any(|module| {
      let named = |expr: hir::ExprId, wanted: &str| matches!(&module.exprs[expr], hir::Expr::Name(name) if name == wanted);
      let mut read = 0;
      let mut followed = 0;
      for (id, expr) in module.exprs.iter() {
        match expr {
          hir::Expr::Name(_) if named(id, "setattr") => read += 1,
          hir::Expr::Attribute { object, attr } if attr == "setattr" && named(*object, "builtins") => read += 1,
          // `attrgetter("__dict__")(obj)`.
          hir::Expr::Call { callee, args, .. }
            if matches!(&module.exprs[*callee], hir::Expr::Name(name) | hir::Expr::Attribute { attr: name, .. }
              if name == "attrgetter")
              && args.iter().any(|arg| matches!(&module.exprs[*arg], hir::Expr::Str(name) if name == "__dict__")) =>
          {
            return true;
          }
          hir::Expr::Call { callee, args, .. } if args.len() == 3 && named(*callee, "setattr") => followed += 1,
          _ => {}
        }
      }
      read > followed
    })
  }

  /// Whether the project puts an object in another class (`x.__class__ = C`), so that any object
  /// may have what another class gives.
  pub fn reassigns_classes(&self) -> bool {
    self.checked.assigned.class_reassigned
  }

  /// The statements that only call a coroutine function, whose coroutine nothing keeps: where
  /// each is (its module and range), with the function's name. Not one that was also found to call
  /// something else.
  pub fn dropped_coroutines(&self) -> impl Iterator<Item = (usize, TextRange, &str)> {
    let dropped = self.checked.coroutines.calls_dropped.iter();
    dropped.filter_map(|((module, call), function)| {
      let range = self.modules()[*module].span(*call);
      Some((*module, range, function.as_deref()?))
    })
  }

  /// What was inferred, for each file in the order given.
  pub fn finish(self) -> Vec<Inferred> {
    let globals: Vec<_> = (0..self.modules().len())
      .map(|id| self.checked.globals(id))
      .collect();
    let found = self.checked.diagnostics.into_iter().zip(self.checked.signatures);
    (self.project.syntax.iter().cloned().zip(found).zip(globals))
      .map(|((mut findings, (types, mut signatures)), globals)| {
        findings.extend(types);
        signatures.sort_by_key(|signature| signature.span.start());
        Inferred {
          findings,
          globals,
          signatures,
        }
      })
      .collect()
  }
}

/// A class of the project.
#[derive(Clone, Copy)]
pub struct Class<'a> {
  pub id: ClassId,
  info: &'a ClassInfo,
  analysis: &'a Analysis<'a>,
}

impl<'a> Class<'a> {
  pub fn name(self) -> &'a str {
    &self.info.name
  }

  /// The classes of the project it finds attributes in, in order, itself first.
  pub fn mro(self) -> impl Iterator<Item = Class<'a>> {
    self.info.mro.iter().map(move |id| self.analysis.class(*id))
  }

  /// The classes of the project that inherit from it, and itself.
  pub fn subclasses(self) -> impl Iterator<Item = Class<'a>> {
    let subclasses = &self.analysis.subclasses[self.id];
    subclasses.iter().map(move |id| self.analysis.class(*id))
  }

  /// The functions defined directly in its body.
  pub fn methods(self) -> impl Iterator<Item = Function<'a>> {
    let methods = &self.analysis.methods[self.id];
    methods.iter().map(move |id| self.analysis.function(*id))
  }

  /// What the class itself holds, not what it inherits: each name with its value.
  pub fn attributes(self) -> impl Iterator<Item = (&'a str, &'a Ty)> {
    self.info.attrs.iter().map(|(name, value)| (name.as_str(), value))
  }

  /// Whether the class itself, not one it inherits from, holds `name`.
  pub fn holds(self, name: &str) -> bool {
    self.info.attrs.contains_key(name)
  }

  /// What annotations in it say its objects have (`name: T`, `self.name: T`).
  pub fn declares(self) -> impl Iterator<Item = &'a str> {
    self.info.declared.keys().map(String::as_str)
  }

  /// Whether its objects have room only for what a `__slots__` lists, as far as the class itself
  /// goes: it has one, written out, without `__dict__`, and nothing else takes what is set on them.
  /// Python 2 heeds `__slots__` only in a class built on `object`, which is not told apart here.
  pub fn has_only_slots(self) -> bool {
    let info = self.info;
    self.holds("__slots__")
      && !info.slots_unknown
      && !info.slots.iter().any(|slot| slot == "__dict__")
      && !info.outside
      && !info.holds_dict
      && !info.writes_hooked
      && !info.decorated
      && !info.changed_in_project
      && info.metaclass.is_none()
      && !self.analysis.modules()[info.module].python2
  }

  /// Whether no object of it can be given `attr`, however that is tried: its `__slots__`, and those of every
  /// class the object may be of, leave it no `__dict__` and do not list the name (3.3.2.4), and no class of
  /// them is given names that are worked out.
  pub fn has_no_room_for(self, attr: &str) -> bool {
    !self.has_unknown_base()
      && self.subclasses().flat_map(Class::mro).all(|member| {
        member.has_only_slots() && !member.info.set_by_name && !member.slots().any(|slot| member.mangled(slot) == attr)
      })
  }

  /// Whether assigning `attr` on an object of it raises: it is a property that has no setter, and
  /// nothing else takes the assignment (3.3.2.2).
  pub fn refuses_assignment(self, attr: &str) -> bool {
    let plain = self.mro().all(|class| {
      let info = class.info;
      !info.writes_hooked
        && !info.replaced
        && !info.changed_in_project
        && !info.unknown_base
        && !class.holds("__setattr__")
    });
    let held = self
      .mro()
      .find_map(|class| class.info.attrs.get(attr).map(|held| (class, held)));
    plain
      && held.is_some_and(|(class, held)| {
        let Ty::Descriptor(DescriptorKind::Property(Accessor::Missing, _), getter) = held else {
          return false;
        };
        // One given names not known may have been given another there. One whose getter is left for a
        // subclass to write is replaced by it.
        let written = |getter: Function<'_>| !getter.is_left_to_write() && !getter.is_abstract();
        !class.info.set_by_name
          && matches!(&**getter, Ty::Function { id, .. } if written(self.analysis.function(*id)))
      })
  }

  /// Whether calling the class gives an object of it: neither it nor a metaclass of the project's makes
  /// something else of the call.
  pub fn makes_its_objects(self) -> bool {
    let calls = |class: ClassId| {
      self
        .analysis
        .class(class)
        .mro()
        .any(|class| class.holds("__call__"))
    };
    self
      .mro()
      .all(|class| !class.holds("__new__") && !class.info.metaclass.is_some_and(calls))
  }

  /// The names its `__slots__` lists, as written.
  pub fn slots(self) -> impl Iterator<Item = &'a str> {
    self.info.slots.iter().map(String::as_str)
  }

  /// Whether a base it lists is not known at all: it may be a subclass of any class.
  pub fn has_unknown_base(self) -> bool {
    self.info.unknown_base
  }

  /// Whether every base it and the classes it inherits from list, that is not of the project, is a
  /// class of the standard library whose objects have what its stub, and the interpreters, say (see
  /// [`Class::library_gives`]). Not one whose metaclass makes something else of what a class body
  /// holds (`Enum`), nor a metaclass, nor one a metaclass of the project makes.
  fn library_bases_known(self) -> bool {
    self.info.mro.iter().all(|id| {
      let info = &self.analysis.checked.classes[*id];
      let made_plainly = !info.metatype && info.metaclass.is_none();
      made_plainly
        && info
          .library_bases
          .as_ref()
          .is_some_and(|bases| bases.iter().all(|base| self.analysis.checked.stdlib.makes_instances_of(*base)))
    })
  }

  /// Whether a class of the standard library it is built on may give its objects `attr`.
  pub fn library_gives(self, attr: &str) -> bool {
    let bases = &self.info.library_bases;
    bases.iter().flatten().any(|base| !self.analysis.checked.stdlib.stub_class_never_has(*base, attr))
  }

  /// Whether its objects may have attributes that nothing in the code says they are given: it
  /// has a base or a metaclass from outside the project, but for a class of the standard library
  /// that is known (see [`Class::library_gives`]), or a decorator; it answers reads or
  /// writes itself (`__getattr__`, `__setattr__`); or it is changed in a way not followed. What
  /// code outside the project may do with the class is not counted, as it never is known.
  pub fn may_have_more(self) -> bool {
    let info = self.info;
    let known = self.library_bases_known();
    (info.outside && !known)
      // What `dict` gives it is not listed among what the project sets.
      || info.holds_dict
      || info.changed_in_project
      || info.reads_hooked
      || info.writes_hooked
      || (info.construction_unknown && !known)
      || info.decorated
      || info.slots_unknown
      || ["__getattr__", "__getattribute__", "__setattr__"]
        .iter()
        .any(|hook| self.holds(hook))
  }

  /// Whether what its objects hold may be read in ways not seen in the code: by a base from
  /// outside the project, by its own `__getattribute__`, or by what replaced the class. Not by
  /// `__getattr__`, which answers only for what is missing.
  pub fn may_be_read_unseen(self) -> bool {
    self.mro().any(|base| {
      let base = base.info;
      base.outside || base.replaced || base.reads_hooked
    })
  }

  /// `attr` as Python stores it when it is written in a method of this class: `__x` is
  /// `_Class__x` (6.2.1).
  pub fn mangled(self, attr: &str) -> String {
    crate::infer::mangled(self.name(), attr).into_owned()
  }
}

/// A function or method of the project.
#[derive(Clone, Copy)]
pub struct Function<'a> {
  pub id: FuncId,
  info: &'a FuncInfo<'a>,
  analysis: &'a Analysis<'a>,
}

impl<'a> Function<'a> {
  pub fn name(self) -> &'a str {
    &self.info.def.name
  }

  /// The module it is defined in.
  pub fn module(self) -> usize {
    self.info.module
  }

  /// The class it is defined directly in the body of.
  pub fn class(self) -> Option<Class<'a>> {
    self.info.class.map(|class| self.analysis.class(class))
  }

  pub fn definition(self) -> &'a hir::FunctionDef {
    self.info.def
  }

  /// The expressions its definition is written in terms of.
  pub fn exprs(self) -> &'a la_arena::Arena<hir::Expr> {
    &self.analysis.modules()[self.info.module].exprs
  }

  /// What its body does with its first parameter, `self` in a method.
  pub fn on_self(self) -> &'a FirstParamUse {
    &self.info.def.on_first
  }

  /// What its body reads from its first parameter through `getattr`, under names worked out
  /// (see [`FunctionInfo::read_by_name`](crate::infer::FuncInfo)): unlike those written out,
  /// not mangled.
  pub fn read_by_name(self) -> &'a [(String, TextRange)] {
    &self.info.read_by_name
  }

  /// Whether its class holds it as a `classmethod`: it is called with the class.
  pub fn takes_the_class(self) -> bool {
    let held = self
      .class()
      .and_then(|class| class.info.attrs.get(self.name()));
    matches!(held, Some(Ty::Descriptor(DescriptorKind::Class, function))
      if matches!(&**function, Ty::Function { id, .. } if *id == self.id))
  }

  /// Whether it raises `NotImplementedError` in its body, outside any block: it is left for a
  /// subclass to write, or the class does not support it.
  pub fn is_left_to_write(self) -> bool {
    let exprs = self.exprs();
    let named = |expr: hir::ExprId| matches!(&exprs[expr], hir::Expr::Name(name) if name == "NotImplementedError");
    self.definition().body.iter().any(|stmt| {
      let hir::Stmt::Raise {
        value: Some(raised), ..
      } = stmt
      else {
        return false;
      };
      match &exprs[*raised] {
        hir::Expr::Call { callee, .. } => named(*callee),
        _ => named(*raised),
      }
    })
  }

  /// Whether a decorator says it is abstract (`@abstractmethod`): a subclass is to write it.
  fn is_abstract(self) -> bool {
    let exprs = self.exprs();
    let abstract_name = |expr: hir::ExprId| match &exprs[expr] {
      hir::Expr::Name(name) | hir::Expr::Attribute { attr: name, .. } => {
        name.starts_with("abstract")
      }
      _ => false,
    };
    self
      .definition()
      .decorators
      .iter()
      .any(|call| matches!(&exprs[*call], hir::Expr::Call { callee, .. } if abstract_name(*callee)))
  }

  /// Whether it is a method called with the object as its first argument: it is not decorated, or
  /// what its decorators make of it hands the object on (a property, a function that wraps it).
  pub fn takes_the_object(self) -> bool {
    let exprs = self.exprs();
    let checked = &self.analysis.checked;
    let held = |expr: hir::ExprId| match &exprs[expr] {
      hir::Expr::Name(name) => checked.held_by_module(self.info.module, name),
      _ => None,
    };
    self.info.class.is_some()
      && !IMPLICIT_CLASS_METHODS.contains(&self.name())
      && self.info.def.decorators.iter().all(|call| {
        let hir::Expr::Call { callee, .. } = &exprs[*call] else {
          return false;
        };
        let known = match &exprs[*callee] {
          hir::Expr::Name(name) => matches!(name.as_str(), "property" | "cached_property"),
          hir::Expr::Attribute { attr, .. } => {
            matches!(attr.as_str(), "setter" | "getter" | "deleter" | "cached_property")
          }
          _ => false,
        };
        known || checked.hands_object_on(self.info.module, *callee, &held)
      })
  }
}

/// Whether `import` (an `import` or `from ... import` without dots) names a module of the
/// importing module's own package, `is_sibling` says.
fn import_names_sibling(import: &hir::ModuleImport, is_sibling: &dyn Fn(&str) -> bool) -> bool {
  import.module.as_deref().is_some_and(|module| {
    module != "__future__" && is_sibling(module.split('.').next().unwrap_or(module))
  })
}
