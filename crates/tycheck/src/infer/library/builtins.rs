//! `builtins`: the functions Python has without an import, called by their own names where the
//! module gives the name no other meaning.

mod calls;

use crate::ty::SetKind;
use diagnostics::{Diagnostic, Rule};
use hir::{Expr, ExprId};

use super::TyCheck;
use crate::infer::uses::Need;
use crate::infer::call::{DECLARED_NOTE, GIVEN_REVEAL_NOTE, UNSEEN_REVEAL_NOTE, iterator_over, literal_strs, same_for_each};
use crate::infer::collections;
use crate::ty::{self, CALL, DescriptorKind, IterOf, Ty};

/// Builtins that iterate over their only argument.
pub(in crate::infer) const ITERATING_BUILTINS: &[&str] = &[
  "all",
  "any",
  "enumerate",
  "frozenset",
  "iter",
  "list",
  "max",
  "min",
  "set",
  "sorted",
  "sum",
  "tuple",
];

/// Builtins that neither change the objects passed to them nor hand them back (beyond calling
/// dunders such as `__len__` or `__str__`, which are assumed not to). A builtin that returns its
/// argument's elements, like `sorted`, is not one of these: its result holds the same objects.
pub(in crate::infer) const PURE_BUILTINS: &[&str] = &[
  "abs",
  "all",
  "any",
  "bool",
  "range",
  "slice",
  "memoryview",
  "callable",
  "float",
  "format",
  "hash",
  "hasattr",
  "id",
  "int",
  "isinstance",
  "issubclass",
  "len",
  "print",
  "range",
  "repr",
  "round",
  "str",
  "sum",
  "type",
];

/// The builtins among [`PURE_BUILTINS`] that go through what a container holds and run its
/// methods: formatting, adding, testing or hashing each element.
pub(in crate::infer) const CONTENT_USING_BUILTINS: &[&str] = &[
  "all", "any", "format", "hash", "print", "repr", "str", "sum",
];

/// Most numbers a `range` with known bounds is followed through one by one: as many as a loop
/// goes through item by item.
const MAX_RANGE: usize = 64;

/// The numbers `range(*bounds)` gives, when there are no more than [`MAX_RANGE`]. `None` for a
/// step of 0, which raises.
fn range_numbers(bounds: &[i64]) -> Option<Vec<i64>> {
  let (start, stop, step) = match *bounds {
    [stop] => (0, stop, 1),
    [start, stop] => (start, stop, 1),
    [start, stop, step] if step != 0 => (start, stop, step),
    _ => return None,
  };
  let mut numbers = Vec::new();
  let mut number = start;
  while (step > 0 && number < stop) || (step < 0 && number > stop) {
    if numbers.len() == MAX_RANGE {
      return None;
    }
    numbers.push(number);
    number = number.checked_add(step)?;
  }
  Some(numbers)
}

/// What `sorted` makes of `count` items (when that is known) that are each `element`: a new
/// list of as many, each any of them, since the order they come in is not worked out.
fn sorted_list(element: Ty, count: Option<usize>) -> Ty {
  match count {
    Some(0) => Ty::list_of(Vec::new()),
    Some(count) if count <= ty::MAX_ENTRIES && element != Ty::Never => {
      Ty::list_of(vec![element; count])
    }
    _ => Ty::List(Box::new(element), None),
  }
}

/// Whether `namespace`, given to `exec` or `eval` as the globals to run in, may be a module's
/// own: `globals()`, `vars(...)`, `locals()` at module level, or what is read as a `__dict__`,
/// `__globals__` or `f_globals`. A dictionary under any other name is taken to be one of its
/// own (`globals()` already made everything the module holds unknown where it was called).
fn may_be_module_namespace(module: &hir::Module, namespace: ExprId) -> bool {
  match &module.exprs[namespace] {
    Expr::Call { callee, .. } => matches!(
      &module.exprs[*callee],
      Expr::Name(name) if matches!(name.as_str(), "globals" | "vars" | "locals")
    ),
    Expr::Attribute { attr, .. } => {
      matches!(attr.as_str(), "__dict__" | "__globals__" | "f_globals")
    }
    _ => false,
  }
}

impl TyCheck<'_> {
  /// A call of builtin `name`, which the module does not give another meaning: what it does
  /// and gives, or `None` for a call nothing is said of here.
  pub(in crate::infer) fn builtin_call(
    &mut self,
    call: ExprId,
    name: &str,
    args: &[ExprId],
    keywords: &[(String, ExprId)],
  ) -> Option<Ty> {
    let module = self.module;
    match name {
      // The class body's names, to be written to under any name.
      "locals" | "vars" if args.is_empty() && self.scope.in_class_body() => {
        if let Some(class) = self.class_stack.last() {
          self.classes[*class].opaque = true;
          self.classes[*class].replaced = true;
          self.classes[*class].changed_in_project = true;
          let class = *class;
          crate::heap::giving_up_for("its body's names written through `locals()` or `vars()`", || {
            self.note_class_given_up(class)
          });
        }
      }
      // The module's names, as a dict: what is done through it is done to them.
      "locals" | "vars" if args.is_empty() && self.scope.at_module_level() => {
        match self.namespace_of(self.current) {
          Some(namespace) => return Some(namespace),
          None => self.scope.forget_module(),
        }
      }
      "globals" => match self.namespace_of(self.current) {
        Some(namespace) => return Some(namespace),
        None => self.scope.forget_module(),
      },
      // `vars(module)`, for a module of the project: its names likewise.
      "vars"
        if let [arg] = args
          && keywords.is_empty()
          && let Some(Ty::Module(name)) = self.peek_name(*arg)
          && let Some(module) = self.index.module(&name)
          && let Some(namespace) = self.namespace_of(module) =>
      {
        return Some(namespace);
      }
      // `vars(obj)` is `obj.__dict__`: only read (gone through, indexed, asked for its items),
      // what the object holds; anywhere else, the object's attributes may be changed through
      // it, and it is handed on.
      "vars" if let [arg] = args && keywords.is_empty() => {
        let object_ty = self.infer_expr(*arg);
        // A function's: the dict itself.
        if let Some(dict) = Self::function_dict(&object_ty) {
          return Some(Ty::Ref(dict));
        }
        if self.usage.reading_dict == Some(self.here(call))
          && let Some(namespace) = self.object_dict(&object_ty)
        {
          return Some(namespace);
        }
        if self.usage.reading_dict != Some(self.here(call)) {
          self.note_given_unseen_names(&object_ty);
        }
        self.escape_expr(*arg, &object_ty);
        self.note_alias(*arg);
        return Some(Ty::External);
      }
      // `__import__("a.b")`, the name written out (or an f-string of known values): `a`,
      // as `import a.b` binds it, or `a.b` itself when a `fromlist` is given, as for
      // `from a.b import ...`. Not relative (a `level` given).
      "__import__"
        if let Some(first) = args.first()
          && let Some(name) = self.name_written(*first)
          && args.len() <= 4
          && keywords.iter().all(|(keyword, _)| keyword != "level") =>
      {
        let fromlist = args
          .get(3)
          .or_else(|| {
            keywords
              .iter()
              .find(|(keyword, _)| keyword == "fromlist")
              .map(|(_, value)| value)
          })
          .copied();
        for arg in args {
          self.infer_expr(*arg);
        }
        for (_, value) in keywords {
          self.infer_expr(*value);
        }
        let named = match fromlist.map(|list| &module.exprs[list]) {
          None => false,
          Some(Expr::List(items) | Expr::Tuple(items)) => !items.is_empty(),
          // A `fromlist` that may be empty or not.
          Some(_) => {
            self.imported_by_name(&None);
            return Some(Ty::External);
          }
        };
        let imported = self.import_named(&name, None)?;
        return Some(match named {
          true => imported,
          false => {
            let top = name.split('.').next().unwrap_or(&name);
            self.module_value(top)
          }
        });
      }
      // A module imported by a name not known, or reloaded: one of the project may run.
      // `__import__` reads `globals` only to tell which package a relative name is in, and
      // ignores `locals` (Library Reference, `__import__`): the namespaces it is given are not
      // handed on. Which module it gives is not known.
      "__import__" => {
        self.imported_by_name(&None);
        for arg in args {
          self.infer_expr(*arg);
        }
        for (_, value) in keywords {
          self.infer_expr(*value);
        }
        return Some(Ty::External);
      }
      "reload" => self.imported_by_name(&None),
      // Code run in the module's namespace: it is handed everything the module holds, as
      // code not followed is handed what it is given, and may bind any of its names. Given a
      // namespace of its own, it binds names there: it changes the module no more than any
      // other code that is not followed.
      "exec" | "eval" => {
        let namespace = args.get(1).or_else(|| {
          keywords
            .iter()
            .find(|(k, _)| k == "globals")
            .map(|(_, v)| v)
        });
        // A program not written out may give what it finds there attributes of any name. One that
        // is says which itself, unless it works them out.
        let works_out = |program: &str| program.contains("setattr") || program.contains("__dict__");
        let unseen = match args.first().map(|program| &module.exprs[*program]) {
          Some(Expr::Str(program)) => works_out(program),
          // Written out but for some parts (`f"def f({params}): ..."`): what it does is said by
          // what is written, unless a part is the name of an attribute.
          Some(Expr::FString(pieces)) if matches!(pieces.first(), Some(hir::FStringPiece::Text(_))) => {
            let mut pieces = pieces.iter().peekable();
            std::iter::from_fn(|| pieces.next().map(|piece| (piece, pieces.peek().is_some()))).any(|(piece, more)| {
              matches!(piece, hir::FStringPiece::Text(text) if works_out(text) || (more && text.ends_with('.')))
            })
          }
          _ => name == "exec",
        };
        if unseen {
          let namespaces = args.iter().skip(1).chain(keywords.iter().map(|(_, value)| value));
          let namespaces = namespaces.filter(|namespace| !may_be_module_namespace(module, **namespace));
          let given: Vec<Ty> = namespaces
            .flat_map(|namespace| match &module.exprs[*namespace] {
              Expr::Dict(items) => items.iter().map(|(_, value)| *value).collect(),
              _ => vec![*namespace],
            })
            .filter_map(|held| self.peek_value(held))
            .collect();
          for namespace in given {
            self.note_given_unseen_names(&namespace);
          }
          if namespace.is_none_or(|namespace| may_be_module_namespace(module, *namespace)) {
            let held = self.scope.module_variables(self.current).into_values();
            for value in held.chain(self.scope.locals()).collect::<Vec<_>>() {
              self.note_given_unseen_names(&value);
            }
          }
        }
        if namespace.is_none_or(|namespace| may_be_module_namespace(module, *namespace)) {
          self.hand_namespace(self.current);
        }
        // And in the function's, by default or as `locals()`: it may change what each name holds.
        let gives_locals = |given: &ExprId| {
          matches!(&module.exprs[*given], Expr::Call { callee, .. }
            if matches!(&module.exprs[*callee], Expr::Name(name) if matches!(name.as_str(), "locals" | "vars")))
        };
        let mut given = args.iter().skip(1).chain(keywords.iter().map(|(_, value)| value));
        if namespace.is_none() || given.any(gives_locals) {
          let held = self.scope.locals();
          self.escape_all(&held);
        }
      }
      _ => {}
    }
    self.constrain_builtin_args(name, args);
    // A generator expression handed to one of these is gone through now.
    if matches!(
      name,
      "list" | "tuple" | "set" | "frozenset" | "dict" | "sum" | "sorted" | "min" | "max"
    ) && let [first, rest @ ..] = args
    {
      self.usage.consumed_now = Some(self.here(*first));
      // `min(a, b)` compares them.
      if rest.is_empty() || !matches!(name, "min" | "max") {
        self.runs_through(*first);
      }
    }
    // These go through it now too, until an item decides: `any` at the first truthy one, `all`
    // at the first falsy one.
    if matches!(name, "any" | "all")
      && let [first] = args
    {
      self.usage.consumed_now = Some(self.here(*first));
      self.usage.stops_when = Some((self.here(*first), name == "any"));
    }
    let (result, not_iterable) = self.with(|this| &mut this.usage.consumed_not_iterable, false, |this| {
      match keywords.is_empty() {
        true => this.infer_builtin_call(name, args),
        false => this.infer_keyed_builtin(name, args, keywords),
      }
    });
    // Handed something it cannot go through, it raises `TypeError`.
    if not_iterable {
      return Some(Ty::Never);
    }
    if let Some(ty) = result {
      // These compare or hash the elements they are given, which the result still holds.
      match name {
        "sorted" | "min" | "max" => self.used_through(&ty, crate::infer::COMPARING),
        "set" | "frozenset" => self.hashed_through(&ty, crate::infer::HASHING),
        _ => {}
      }
      return Some(ty);
    }
    None
  }

  /// Runs the method that builtin `builtin` calls implicitly on `object`, for what it does;
  /// what it returned, if the class defines one.
  pub(in crate::infer) fn touch_dunders(&mut self, builtin: &str, object: &Ty) -> Option<Ty> {
    // In order of preference: the first one the class defines is the one that is called.
    let candidates: &[&str] = match builtin {
      "print" | "str" => &["__str__", "__repr__"],
      "format" => &["__format__", "__str__", "__repr__"],
      "range" => &["__index__"],
      "repr" => &["__repr__"],
      "bool" => &["__bool__", "__len__"],
      "abs" => &["__abs__"],
      "int" => &["__int__", "__index__"],
      "float" => &["__float__", "__index__"],
      "hash" => &["__hash__"],
      "round" => &["__round__"],
      "any" | "all" | "sum" => &["__iter__"],
      _ => &[],
    };
    candidates
      .iter()
      .find_map(|dunder| self.call_dunder(object, dunder, Vec::new()))
  }

  /// `isinstance(object, class)` (`hook` `__instancecheck__`) or `issubclass(object, class)`
  /// (`__subclasscheck__`), where `class`, or a class in the tuple it is, has a metaclass of the
  /// project that defines `hook` (data model 3.3.4): what Python does, each class of the tuple
  /// tried in order until one says yes. For such a class the hook is called with the class and
  /// `object`, and what it returns is taken as a bool; `isinstance` does not call it for an
  /// object whose type is the class itself. A hook that may or may not be called (after a
  /// class whose answer is not known) is followed on a path of its own. What the call gives:
  /// `None` where no class has the hook, so that the check is the usual one.
  fn checked_by_hook(
    &mut self,
    object: &Ty,
    class_expr: ExprId,
    class: &Ty,
    hook: &str,
  ) -> Option<Option<bool>> {
    let instance = hook == "__instancecheck__";
    let items: Vec<(ExprId, Ty)> = match (class, &self.module.exprs[class_expr]) {
      (Ty::Tuple(tys), Expr::Tuple(exprs)) if exprs.len() == tys.len() => {
        exprs.iter().copied().zip(tys.iter().cloned()).collect()
      }
      (Ty::Tuple(tys), _) => tys.iter().map(|ty| (class_expr, ty.clone())).collect(),
      (other, _) => vec![(class_expr, other.clone())],
    };
    let hooked = |this: &Self, ty: &Ty| match ty {
      Ty::Class { id, .. } => this.metaclass_hook(*id, hook),
      _ => None,
    };
    if !items.iter().any(|(_, ty)| hooked(self, ty).is_some()) {
      return None;
    }
    // Whether each class is tried: certainly, maybe (`None`), or not.
    let mut tried = Some(true);
    let mut answers = Vec::new();
    for (expr, ty) in items {
      if tried == Some(false) {
        break;
      }
      let answer = match (hooked(self, &ty), &ty) {
        (Some(function), Ty::Class { id, .. }) => {
          let exact = if instance { self.of_exactly(object, *id) } else { Some(false) };
          match exact {
            Some(true) => Some(true),
            exact => {
              let conditional = tried != Some(true) || exact.is_none();
              let before = conditional.then(|| self.scope.clone());
              let given = match self.call_value(function, vec![ty.clone(), object.clone()]) {
                Some(given) => self.truthiness_of(&given),
                None => {
                  self.run_unseen(function);
                  self.escape(object);
                  None
                }
              };
              if let Some(before) = before {
                self.scope.merge_as(before, super::super::Cause::Ordinary(self.depth()));
                self.scope.leave_conditions(self.depth());
              }
              // Of the class itself, it is one without asking.
              match exact {
                None => given.filter(|given| *given),
                _ => given,
              }
            }
          }
        }
        _ if instance => self.instance_of(object, expr, &ty),
        _ => self.subclass_of(object, &ty),
      };
      answers.push((tried, answer));
      tried = match (tried, answer) {
        (_, Some(false)) => tried,
        (Some(true), Some(true)) => Some(false),
        (Some(false), _) => Some(false),
        _ => None,
      };
    }
    Some(
      if answers.iter().any(|(tried, answer)| *tried == Some(true) && *answer == Some(true)) {
        Some(true)
      } else if answers.iter().all(|(_, answer)| *answer == Some(false)) {
        Some(false)
      } else {
        None
      },
    )
  }

  /// Whether the type of `object` is class `class` itself, when that is known.
  fn of_exactly(&self, object: &Ty, class: usize) -> Option<bool> {
    if self.scope.heap.is_declared(object) {
      return None;
    }
    match object {
      Ty::Ref(crate::ty::ObjectRef {
        kind: crate::ty::ObjectKind::Instance(own),
        ..
      }) => Some(*own == class),
      Ty::Union(members) => same_for_each(members.iter().map(|member| self.of_exactly(member, class))),
      Ty::External | Ty::Error | Ty::Declared(_) | Ty::Duck(_) | Ty::Ref(_) => None,
      Ty::Class { id, .. } => Some(self.classes[*id].metaclass == Some(class)),
      Ty::Instance { class: own, .. } => Some(*own == class),
      _ => Some(false),
    }
  }

  /// Whether library class `own`, by the number of its stub, is library class `target` or
  /// inherits from it, when that is certain. What the stubs list is what Python has for the
  /// builtin classes; of any other, a base may be missing from them, or an abstract class may
  /// claim it (`ABC.register`, `__subclasshook__`).
  pub(in crate::infer) fn library_subclass(&self, own: u32, target: u32) -> Option<bool> {
    let name = |id: u32| match &*self.stdlib.get(id) {
      crate::stubs::StubItem::Class { name, .. } => Some(name.clone()),
      _ => None,
    };
    let (own_name, target_name) = (name(own)?, name(target)?);
    let builtin = |name: &str| name.starts_with("builtins.") || name == "types.NoneType";
    if target_name == "builtins.object" || self.stdlib.inherits(own, target) {
      Some(true)
    } else if self.stdlib.inherits(target, own) || (builtin(&own_name) && builtin(&target_name)) {
      Some(false)
    } else {
      None
    }
  }

  /// Whether class `class` of the project inherits from library class `target`, by the number
  /// of its stub, when that is certain: what it and each class it inherits from list as bases.
  pub(in crate::infer) fn inherits_library(&self, class: usize, target: u32) -> Option<bool> {
    let crate::stubs::StubItem::Class { name, source, .. } = &*self.stdlib.get(target) else {
      return None;
    };
    if name == "builtins.object" {
      return Some(true);
    }
    let mro = &self.classes[class].mro;
    if mro
      .iter()
      .any(|base| self.classes[*base].replaced || self.classes[*base].handed_on)
    {
      return None;
    }
    // Another library's class may be abstract, and claim what does not inherit from it.
    let mut all_known = source == "builtins";
    for base in mro {
      let Some(listed) = &self.classes[*base].library_bases else {
        all_known = false;
        continue;
      };
      for own in listed {
        match self.library_subclass(*own, target) {
          Some(true) => return Some(true),
          Some(false) => {}
          None => all_known = false,
        }
      }
    }
    all_known.then_some(false)
  }

  /// `issubclass(object, class)`, when it is certain: `object` is a class (or each of several
  /// gives the same answer), and `class` a class or a tuple of them, each the project's or the
  /// standard library's.
  pub(in crate::infer) fn subclass_of(&self, object: &Ty, class: &Ty) -> Option<bool> {
    if self.scope.heap.is_declared(object) {
      return None;
    }
    if let Ty::Union(members) = object {
      return same_for_each(members.iter().map(|member| self.subclass_of(member, class)));
    }
    match (object, class) {
      (_, Ty::Tuple(classes)) => {
        let each: Vec<Option<bool>> = classes
          .iter()
          .map(|class| self.subclass_of(object, class))
          .collect();
        if each.contains(&Some(true)) {
          Some(true)
        } else if each.iter().all(|known| *known == Some(false)) {
          Some(false)
        } else {
          None
        }
      }
      // Its metaclass's `__subclasscheck__` decides (3.3.4).
      (Ty::Class { .. }, Ty::Class { id: class, .. })
        if self.metaclass_hook(*class, "__subclasscheck__").is_some() =>
      {
        None
      }
      (Ty::Class { id: object, .. }, Ty::Class { id: class, .. }) => {
        self.is_instance_of(*object, *class)
      }
      (_, Ty::Union(classes)) => {
        same_for_each(classes.iter().map(|class| self.subclass_of(object, class)))
      }
      (Ty::Class { id, .. }, Ty::Stub(class)) => self.inherits_library(*id, class.id),
      // The library's classes inherit from none of the project's, unless one of those claims
      // them.
      (Ty::Stub(_), Ty::Class { id: class, .. }) => (!self.classes[*class].checks_instances
        && !self.defined.library_class_of.contains_key(class)
        && self.metaclass_hook(*class, "__subclasscheck__").is_none())
      .then_some(false),
      (Ty::Stub(object), Ty::Stub(class)) => self.library_subclass(object.id, class.id),
      _ => None,
    }
  }

  /// What `int(value)`, `float(value)`, `bool(value)`, `str(value)` or `repr(value)` gives,
  /// as the language declares it: always an `int`, `float` or `bool`; a `str` for `str` and
  /// `repr`, or whatever its own `__str__` or `__repr__` gives for an object of the project's
  /// (which may be of a subclass of `str`). A value written out is converted as Python would.
  pub(in crate::infer) fn convert(&mut self, builtin: &str, value: &Ty) -> Ty {
    let given = self.load(value);
    let given = given.undeclared().0.clone();
    let from_dunder = if value.instance_class().is_some() {
      self.touch_dunders(builtin, value)
    } else {
      if CONTENT_USING_BUILTINS.contains(&builtin) {
        self.contents_used_through(value, crate::infer::SHOWING);
      }
      None
    };
    match builtin {
      "int" => Ty::Int(match given {
        Ty::Int(known) => known,
        Ty::Bool(known) => known.map(i64::from),
        Ty::Float(Some(known)) if known.is_finite() && known.abs() < 9.0e18 => {
          Some(known.trunc() as i64)
        }
        Ty::Str(Some(text)) => return self.number_read(builtin, &text, None),
        _ => None,
      }),
      "float" => Ty::Float(match given {
        Ty::Float(known) => known,
        Ty::Int(known) => known.map(|known| known as f64),
        Ty::Bool(known) => known.map(|known| f64::from(u8::from(known))),
        Ty::Str(Some(text)) => return self.number_read(builtin, &text, None),
        _ => None,
      }),
      "bool" => match from_dunder {
        // Its `__bool__` or `__len__` ran above: what it said is the value.
        Some(Ty::Bool(known)) => Ty::Bool(known),
        Some(Ty::Int(known)) => Ty::Bool(known.map(|length| length != 0)),
        Some(_) => Ty::Bool(None),
        None => Ty::Bool(self.truthiness_of(value)),
      },
      _ => match given {
        Ty::Str(Some(text)) if builtin == "str" => Ty::Str(Some(text)),
        // `repr()` of a string, quoted as Python quotes it (see `strings::repr_of`).
        Ty::Str(Some(text)) if builtin == "repr" && !self.scope.heap.is_declared(value) => {
          Ty::Str(crate::infer::strings::repr_of(&crate::infer::strings::Piece::Str(text.to_string())).map(Into::into))
        }
        Ty::Int(Some(known)) => Ty::Str(Some(known.to_string().into())),
        Ty::Bool(Some(known)) => Ty::Str(Some(if known { "True" } else { "False" }.into())),
        Ty::None => Ty::Str(Some("None".into())),
        // Its own method decides: a `str` it gives is the value.
        _ if value.instance_class().is_some() => match from_dunder {
          Some(returned) if matches!(returned, Ty::Str(_) | Ty::StrAround(_)) => returned,
          Some(_) => Ty::External,
          // Not one it defines: `object`'s, which gives a `str`.
          None
            if self
              .class_of(value)
              .is_some_and(|class| !self.classes[class].outside) =>
          {
            Ty::Str(None)
          }
          None => Ty::External,
        },
        Ty::Int(_)
        | Ty::Bool(_)
        | Ty::Float(_)
        | Ty::Str(_) | Ty::StrAround(_)
        | Ty::List(..)
        | Ty::Tuple(_)
        | Ty::TupleOf(_)
        | Ty::Dict { .. }
        | Ty::Set(..)
        | Ty::Function { .. }
        | Ty::Class { .. } => Ty::Str(None),
        // An object that may have a `__str__` of its own, which may give a subclass of `str`:
        // a `str`, as declared.
        _ => self.declared_value(&Ty::Str(None)),
      },
    }
  }

  /// `sorted`, `min` and `max` with `key=`, `reverse=` or `default=`.
  pub(in crate::infer) fn infer_keyed_builtin(
    &mut self,
    name: &str,
    args: &[ExprId],
    keywords: &[(String, ExprId)],
  ) -> Option<Ty> {
    if name == "dict" {
      return self.dict_called(args, keywords);
    }
    let known = |keyword: &str| matches!(keyword, "key" | "reverse" | "default");
    let [iterable] = args else {
      return None;
    };
    if !matches!(name, "sorted" | "min" | "max") || !keywords.iter().all(|(k, _)| known(k)) {
      return None;
    }
    let ty = self.read_only(*iterable);
    let ty = self.gone_through(ty);
    let to_sort = (name == "sorted").then(|| self.to_sort(&ty)).flatten();
    let empty = name != "sorted" && keywords.iter().all(|(keyword, _)| keyword != "default");
    let empty = (empty && self.items_given(&ty) == Some((0, 0))).then(|| ty.clone());
    let (consumed, count) = self.consume_counted(*iterable, ty);
    let elements = consumed.clone().unwrap_or(Ty::Never);
    let mut given = Vec::new();
    // Nothing to sort is an empty list; `min` and `max` of nothing raise, or give the default.
    let mut result = match (consumed, name) {
      (None, "sorted") => Ty::Never,
      (consumed, _) => consumed.unwrap_or(Ty::External),
    };
    let nothing = name != "sorted" && count == Some(0);
    for (keyword, value) in keywords {
      let value = self.infer_expr(*value);
      match keyword.as_str() {
        "key" => self.call_key(&value, elements.clone()),
        "default" if nothing => result = value.clone(),
        "default" => result = Ty::union([result, value.clone()]),
        _ => {}
      }
      given.push((keyword.as_str(), value));
    }
    if let Some(ty) = empty
      && self.compares_nothing(name, &ty, *iterable)
    {
      return Some(Ty::Error);
    }
    let keyword = |name: &str| given.iter().find(|(keyword, _)| *keyword == name).map(|(_, value)| value);
    if let Some((items, ordered)) = to_sort
      && let Some(items) = self.sorted_by(items, ordered, keyword("key"), keyword("reverse"))
      && Ty::trackable(&items)
    {
      return Some(self.alloc(Ty::list_of(items)));
    }
    Some(match name {
      "sorted" => self.alloc(sorted_list(result, count)),
      _ => result,
    })
  }

  /// Whether `max` or `min` of `ty`, what `iterable` gives, has nothing to compare and no `default`:
  /// reported, `ValueError` being raised.
  fn compares_nothing(&mut self, name: &str, ty: &Ty, iterable: ExprId) -> bool {
    let relied = self.relied.on_declared.get();
    let empty = self.items_given(ty) == Some((0, 0));
    if empty {
      let message = format!("`{name}` is given nothing to compare: what it goes through is empty");
      self.error(Rule::BadValue, message, self.module.span(iterable));
    } else {
      self.relied.on_declared.set(relied);
    }
    empty
  }

  /// `dict(...)`, with keywords or not: what the positional argument gives, if there is one (a
  /// copy of a dict, or what pairs hold), and then each keyword, under its name, replacing what
  /// was there. `None` for more than one positional argument, which `dict` does not take.
  pub(in crate::infer) fn dict_called(
    &mut self,
    args: &[ExprId],
    keywords: &[(String, ExprId)],
  ) -> Option<Ty> {
    if args.len() > 1 {
      return None;
    }
    if keywords.is_empty() {
      return self.infer_builtin_call("dict", args);
    }
    // Every argument is evaluated before `dict` copies the positional one: a keyword may change
    // what it holds (`dict(x, b=x.pop("a"))`).
    let argument = args.first().map(|arg| (*arg, self.dict_argument(*arg)));
    let values: Vec<Ty> = keywords.iter().map(|(_, value)| self.infer_expr(*value)).collect();
    let made = match argument {
      None => self.alloc(Ty::dict_of(ty::Entries::default())),
      // A pair that is not a pair fails in `dict`; what it makes is not known.
      Some((arg, ty)) => self
        .dict_from(arg, &ty)
        .unwrap_or_else(|| self.alloc(Ty::dict(Ty::External, Ty::External))),
    };
    let Ty::Ref(target) = made else {
      return Some(made);
    };
    for ((name, _), value) in keywords.iter().zip(values) {
      let Ty::Dict {
        key,
        value: old,
        entries,
        known,
      } = self.scope.heap.contents(target)
      else {
        continue;
      };
      let name = Ty::Str(Some(name.clone().into()));
      let (entries, known) = collections::put_in(entries.as_deref(), known.as_deref(), &name, &value, &|key: &Ty| {
        self.dict_key(key)
      });
      let values = match &entries {
        Some(entries) => Ty::union(entries.values().map(|entry| entry.value.clone())),
        None => Ty::union([*old, value.clone()]),
      };
      let after = match entries {
        Some(entries) => Ty::dict_of(entries.into_inner()),
        None => Ty::Dict {
          key: Box::new(Ty::union([*key, name])),
          value: Box::new(values),
          entries: None,
          known,
        },
      };
      self.scope.heap.store(target, after);
    }
    Some(made)
  }

  /// The argument `dict` is called with, evaluated: pairs written out are kept as they are.
  fn dict_argument(&mut self, iterable: ExprId) -> Ty {
    self.usage.pairs_wanted = Some(self.here(iterable));
    let ty = self.read_only(iterable);
    self.usage.pairs_wanted = None;
    ty
  }

  /// What `dict` makes of `ty`, the value of its argument `iterable`: a copy of a dict as it
  /// holds now, or a dict of what pairs hold, the later of two with one key kept.
  fn dict_from(&mut self, iterable: ExprId, ty: &Ty) -> Option<Ty> {
    let ty = ty.clone();
    let held = self.load(&ty);
    if let Ty::Dict { .. } = held {
      return Some(self.alloc(held));
    }
    if self.refuses_pairs(&ty, iterable) {
      return Some(Ty::Error);
    }
    let pairs: Option<Vec<Ty>> = match &held {
      Ty::Tuple(items) => Some(items.clone()),
      Ty::List(_, Some(items)) => Some((**items).clone()),
      _ => None,
    };
    // Each pair known, in order: under keys written out, what each holds.
    if let Some(pairs) = pairs {
      let mut entries = Some(ty::Entries::default());
      let mut keys = Vec::new();
      let mut values = Vec::new();
      for pair in &pairs {
        let Ty::Tuple(pair) = pair else {
          entries = None;
          keys.push(Ty::External);
          values.push(Ty::External);
          continue;
        };
        let [key, value] = pair.as_slice() else {
          return None;
        };
        match (ty::Key::of(key), &mut entries) {
          (Some(name), Some(entries)) => {
            let entry = ty::Entry {
              value: value.clone(),
              present: true,
            };
            entries.insert(name, entry);
          }
          _ => entries = None,
        }
        keys.push(key.clone());
        values.push(value.clone());
      }
      let made = match entries {
        Some(entries) => Ty::dict_of(entries),
        None => Ty::dict(
          collections::element_of(keys),
          collections::element_of(values),
        ),
      };
      return Some(self.alloc(made));
    }
    // Pairs, as many as they are: each key any of the first items, each value any of the
    // second.
    let element = self.elements_consumed(iterable, &ty, held);
    let members = match &element {
      Ty::Union(members) => members.to_vec(),
      element => vec![element.clone()],
    };
    let mut keys = Vec::new();
    let mut values = Vec::new();
    for member in &members {
      match member {
        Ty::Tuple(pair) if pair.len() == 2 => {
          keys.push(pair[0].clone());
          values.push(pair[1].clone());
        }
        Ty::Never => {}
        _ => return Some(self.alloc(Ty::dict(Ty::External, Ty::External))),
      }
    }
    let made = Ty::dict(
      collections::element_of(keys),
      collections::element_of(values),
    );
    Some(self.alloc(made))
  }

  /// What `map`, `filter` or `zip` gives, `made`: on Python 2, a list of its items, which can be
  /// gone through more than once, not an iterator.
  fn list_on_python2(&mut self, made: Ty) -> Ty {
    if !self.on_python2() {
      return made;
    }
    match made {
      Ty::Iterator(items) => Ty::Iterable(items),
      Ty::View(_, crate::ty::ViewOf::Iterator(_)) => Ty::Iterable(Box::new(self.elements_of(&made))),
      made => made,
    }
  }

  /// What builtin `name` requires of the parameters passed to it: the ones it iterates over
  /// must be iterable, and the function `map` is given must take one argument per iterable.
  pub(in crate::infer) fn constrain_builtin_args(&mut self, name: &str, args: &[ExprId]) {
    let module = self.module;
    if let ("len", [sized]) = (name, args) {
      self.require_dunder(*sized, "__len__");
    }
    let iterated: &[ExprId] = match (name, args) {
      ("zip", args) => args,
      ("map", [function, iterables @ ..]) => {
        if let Expr::Name(name) = &module.exprs[*function] {
          let shape = Ty::Callable {
            params: Some(vec![Ty::External; iterables.len()]),
            keywords: Vec::new(),
            ret: Box::new(Ty::External),
          };
          if self.scope.constrain_param_as(name, CALL, shape) {
            self.note_use(*function, Need::Callable);
          }
        }
        iterables
      }
      // `filter(None, items)` is allowed, so nothing is required of its first argument.
      ("filter", [_, iterable]) => std::slice::from_ref(iterable),
      // With several arguments, `min` and `max` compare the arguments themselves.
      (name, [iterable]) if ITERATING_BUILTINS.contains(&name) => std::slice::from_ref(iterable),
      ("enumerate" | "sorted" | "sum", [iterable, ..]) => std::slice::from_ref(iterable),
      _ => &[],
    };
    // These go through what they are given to the end. `any` and `all` do where no item
    // decides (see `pass_unless_decided`); the others make an iterator that goes through it as
    // it is gone through.
    let to_the_end = matches!(name, "list" | "tuple" | "set" | "frozenset" | "sorted" | "sum" | "min" | "max");
    for arg in iterated {
      if let Expr::Name(parameter) = &module.exprs[*arg] {
        match name {
          "any" | "all" => self.pass_unless_decided(parameter, *arg),
          _ => self.go_through(parameter, *arg, to_the_end),
        }
        if self.scope.constrain_param_elements(parameter, &Ty::External) {
          self.note_use(*arg, Need::Iterate);
        }
      }
    }
  }

  /// The few builtins the checker understands. `None` when `name(args)` is not one of them.
  pub(in crate::infer) fn infer_builtin_call(&mut self, name: &str, args: &[ExprId]) -> Option<Ty> {
    let module = self.module;
    match (name, args) {
      ("reveal_type", [arg]) => self.reveal_type(*arg),
      ("delattr", [object, attr]) => self.call_delattr(*object, *attr),
      // `setattr(object, name, value)` is `object.<name> = value` for whatever string `name`
      // holds (Library Reference, `setattr`), written out or worked out, the object, the name
      // and the value worked out once each, in that order (6.3.4).
      ("setattr", [object, attr, value]) => {
        let object_ty = self.infer_expr(*object);
        let name = self.infer_expr(*attr);
        let value = self.infer_expr(*value);
        Some(self.setattr_by_name(*object, object_ty, *attr, name, value))
      }
      ("any" | "all", [iterable])
        if matches!(&module.exprs[*iterable], Expr::Comprehension(comprehension)
          if comprehension.kind == hir::ComprehensionKind::Generator) =>
        self.any_or_all(name == "any", *iterable),
      ("hasattr", [object, attr]) => self.call_hasattr(*object, *attr),
      ("dir", [object]) => self.call_dir(*object),
      ("isinstance", [object, class]) => self.call_isinstance(*object, *class),
      // `type(name, bases, namespace)` makes a class: a subclass of each base that the
      // checker never sees.
      ("type", [name, bases, namespace])
        if let Some(made) = self.make_type(*name, *bases, *namespace) =>
      {
        Some(made)
      }
      ("type", [name, _, _]) => self.type_not_followed(args, *name),
      ("type", [object]) => {
        let object_ty = self.infer_expr(*object);
        // Its class, `object.__class__`: for a class, the metaclass that made it.
        Some(match self.dict_class(&object_ty) {
          // A dict of a class built on `dict`: that class.
          Some(class) => class.unwrap_or(Ty::External),
          None => self.class_of_value(&self.load(&object_ty)).unwrap_or(Ty::External),
        })
      }
      // `getattr(object, name)`, where `name` holds one of a few names known: each is read,
      // from an object or a class.
      ("getattr", [object, name])
        if let Expr::Name(variable) = &module.exprs[*name]
          && let Some(names) = self.scope.lookup(variable).and_then(literal_strs) =>
      {
        let object_ty = self.infer_expr(*object);
        self.infer_expr(*name);
        Some(self.getattr_each(*object, &object_ty, &names, module.span(*name)))
      }
      ("getattr", [object, name])
        if self.name_written(*name).is_none()
          && !matches!(&module.exprs[*name], Expr::Name(_)) =>
        self.getattr_worked_out(*object, *name),
      ("getattr", [object, name]) if self.name_written(*name).is_none() => self.getattr_unwritten(*object, *name),
      ("getattr", [object, attr]) => {
        let name = self.name_written(*attr)?;
        let object_ty = self.infer_expr(*object);
        self.infer_expr(*attr);
        self.note_read_by_name(*object, std::slice::from_ref(&name), module.span(*attr));
        Some(self.read_named_at(*object, &object_ty, &name, Some(module.span(*attr))))
      }
      // `getattr(object, "attr", default)`: what `object.attr` reads if the object has it, the
      // default if it certainly does not, and either when that is not known. A property's
      // getter may raise `AttributeError`, which gives the default too. Before, the object was
      // handed to code not followed, and forgotten with all it held: peewee's `WrappedNode`
      // asks a column so for `_coerce`, and lost its table on every `desc()`.
      ("getattr", [object, attr_expr, default]) if self.name_written(*attr_expr).is_some() => {
        let attr = &self.name_written(*attr_expr)?;
        let object_ty = self.infer_expr(*object);
        self.infer_expr(*attr_expr);
        let default_ty = self.infer_expr(*default);
        Some(self.getattr_or(*object, &object_ty, attr, &default_ty))
      }
      ("getattr", [object, attr_expr, default]) => self.getattr_with_default(*object, *attr_expr, *default),
      // `exit()` and `quit()`, as the `site` module sets them up: they raise `SystemExit`.
      ("exit" | "quit", [] | [_]) => {
        for arg in args {
          self.infer_expr(*arg);
        }
        Some(Ty::Never)
      }
      ("range" | "xrange", bounds) if (1..=3).contains(&bounds.len()) => self.call_range(name, bounds),
      // `slice(stop)`, `slice(start, stop)` and `slice(start, stop, step)`.
      ("slice", bounds) if (1..=3).contains(&bounds.len()) => {
        let given: Vec<Ty> = bounds.iter().map(|bound| self.infer_expr(*bound)).collect();
        let bounds = match &given[..] {
          [stop] => [Ty::None, stop.clone(), Ty::None],
          [start, stop] => [start.clone(), stop.clone(), Ty::None],
          _ => [given[0].clone(), given[1].clone(), given[2].clone()],
        };
        Some(self.slice_object(&bounds))
      }
      // New, empty collections.
      ("list", []) => Some(self.alloc(Ty::list_of(Vec::new()))),
      ("set", []) => Some(self.alloc(Ty::set_of(SetKind::Set, crate::ty::Entries::default()))),
      ("frozenset", []) => Some(self.alloc(Ty::set_of(SetKind::Frozen, crate::ty::Entries::default()))),
      ("tuple", []) => Some(Ty::Tuple(Vec::new())),
      ("dict", []) => Some(self.alloc(Ty::dict_of(ty::Entries::default()))),
      // `dict(pairs)`: a dict of what the pairs hold, the later of two with one key kept; a
      // copy of a dict given. What is not pairs is not followed here.
      ("dict", [iterable]) => {
        let ty = self.dict_argument(*iterable);
        self.dict_from(*iterable, &ty)
      }
      ("list" | "sorted", [iterable]) => self.list_of(name, *iterable),
      ("set", [iterable]) => self.set_of(SetKind::Set, *iterable),
      ("frozenset", [iterable]) => self.set_of(SetKind::Frozen, *iterable),
      ("tuple", [iterable]) => self.tuple_of(*iterable),
      ("reversed" | "iter", [iterable]) => self.iterator_of(name, *iterable),
      // Iterators, which read what they are made from as they are gone through.
      ("enumerate", [iterable] | [iterable, _]) => {
        let source = self.iterator_source(*iterable);
        Some(iterator_over(vec![source], IterOf::Enumerated))
      }
      ("zip", iterables) if !iterables.is_empty() => {
        let sources = iterables
          .iter()
          .map(|iterable| self.iterator_source(*iterable))
          .collect();
        Some(self.list_on_python2(iterator_over(sources, IterOf::Zipped)))
      }
      ("max" | "min", [iterable]) => {
        let ty = self.read_only(*iterable);
        if self.compares_nothing(name, &ty, *iterable) {
          return Some(Ty::Error);
        }
        let held = self.load(&ty);
        Some(self.elements_consumed(*iterable, &ty, held))
      }
      ("next", [iterator]) => self.call_next(*iterator),
      ("map", [function, iterables @ ..]) if !iterables.is_empty() => self.call_map(*function, iterables),
      ("filter", [function, iterable]) => self.call_filter(*function, *iterable),
      ("max" | "min", several) if several.len() > 1 => {
        let tys: Vec<Ty> = several.iter().map(|arg| self.infer_expr(*arg)).collect();
        Some(Ty::union(tys))
      }
      ("staticmethod" | "classmethod" | "property", [function]) => self.descriptor_of(name, *function),
      ("property", [getter, setter, rest @ ..]) if rest.len() <= 2 => self.call_property(*getter, *setter, rest),
      // `object()`: a new object of `object` itself, as a sentinel is made (`MISSING =
      // object()`), which is no value of another kind.
      ("object", []) => {
        let class = self.stdlib.class_named("builtins", "object")?;
        match self.stdlib.value(class) {
          // In the store, so that it is the object it is (`MISSING is MISSING`).
          Ty::Stub(stub) => Some(self.alloc(Ty::StubInstance(stub, Vec::new()))),
          _ => None,
        }
      }
      ("callable", [object]) => {
        let object_ty = self.infer_expr(*object);
        Some(Ty::Bool(self.is_callable(&object_ty)))
      }
      ("super", []) => self.super_here(),
      ("super", [class, object]) => {
        let class_ty = self.infer_expr(*class);
        let object_ty = self.infer_expr(*object);
        Some(match class_ty {
          Ty::Class { id, .. } => self.super_of(id, object_ty),
          // What the object is looked up on is not known: whatever runs has it.
          _ => {
            self.escape(&object_ty);
            Ty::External
          }
        })
      }
      // Whether a class inherits from another, as its bases say.
      ("issubclass", [object, class]) => {
        let object_ty = self.infer_expr(*object);
        let class_ty = self.infer_expr(*class);
        if self.asks_no_class(*class, &class_ty, &|this, _, class| this.subclass_of(&object_ty, class), "issubclass")
          || self.asked_of_no_class(*object, &object_ty, &class_ty)
        {
          return Some(Ty::Error);
        }
        if let Some(known) = self.checked_by_hook(&object_ty, *class, &class_ty, "__subclasscheck__") {
          return Some(Ty::Bool(known));
        }
        Some(Ty::Bool(self.subclass_of(&object_ty, &class_ty)))
      }
      // Each only asks the value for what it is converted to: an `obj.__dict__` given is
      // only read (the dict's `repr` asks its keys and values for theirs).
      ("int" | "float" | "bool" | "str" | "repr", [value]) => {
        let value_ty = self.read_only(*value);
        if self.refuses_to_convert(name, &value_ty, None, *value) {
          return Some(Ty::Error);
        }
        Some(self.convert(name, &value_ty))
      }
      ("format", [value, spec]) => self.call_format(*value, *spec),
      ("int", [value, base]) => {
        let value_ty = self.infer_expr(*value);
        let base = self.infer_expr(*base);
        if self.refuses_to_convert(name, &value_ty, Some(&base), *value) {
          return Some(Ty::Error);
        }
        self.touch_dunders(name, &value_ty);
        Some(match self.load(&value_ty).undeclared().0 {
          Ty::Str(Some(text)) => self.number_read(name, text, Some(&self.load(&base))),
          _ => Ty::Int(None),
        })
      }
      ("int", []) => Some(Ty::Int(Some(0))),
      ("float", []) => Some(Ty::Float(Some(0.0))),
      ("bool", []) => Some(Ty::Bool(Some(false))),
      ("str", []) => Some(Ty::Str(Some(String::new().into()))),
      ("len", [object]) => self.call_len(*object),
      _ => None,
    }
  }
}

impl TyCheck<'_> {
  /// The attribute name `expr` writes out: a string, or an f-string of text and names that
  /// hold known strings, numbers, `bool`s or `None` (`f"get_{kind}"`), read without running
  /// anything.
  pub(in crate::infer) fn name_written(&self, expr: ExprId) -> Option<String> {
    match &self.module.exprs[expr] {
      Expr::Str(name) => Some(name.clone()),
      Expr::FString(pieces) => {
        let mut text = String::new();
        for piece in pieces {
          match piece {
            hir::FStringPiece::Text(written) => text.push_str(written),
            hir::FStringPiece::Value(value) => {
              let Expr::Name(name) = &self.module.exprs[*value] else {
                return None;
              };
              let held = self.scope.lookup(name)?;
              if self.scope.heap.is_declared(held) {
                return None;
              }
              match held {
                Ty::Str(Some(value)) => text.push_str(value),
                Ty::Int(Some(value)) => text.push_str(&value.to_string()),
                Ty::Bool(Some(value)) => text.push_str(if *value { "True" } else { "False" }),
                Ty::None => text.push_str("None"),
                _ => return None,
              }
            }
            hir::FStringPiece::Spec { .. } | hir::FStringPiece::Formatted(_) => return None,
          }
        }
        Some(text)
      }
      _ => None,
    }
  }
}

impl TyCheck<'_> {
  /// `getattr(object, name)` with no default, `name` one of `names`: `object.<name>` for each
  /// (built-in functions, `getattr`). Under the one name it can be, one the object certainly
  /// lacks raises `AttributeError`, as the read written out would (reported at `at`); under one
  /// of several, it may.
  fn getattr_each(&mut self, object: ExprId, object_ty: &Ty, names: &[String], at: diagnostics::TextRange) -> Ty {
    self.note_read_by_name(object, names, at);
    if let [name] = names {
      return self.read_named_at(object, object_ty, name, Some(at));
    }
    let read: Vec<Ty> = names
      .iter()
      .map(|attr| {
        if self.has_attribute(object_ty, attr) == Some(false) && self.property_getter(object_ty, attr).is_none() {
          self.report(Diagnostic::new(
            Rule::MaybeMissingAttribute,
            format!("`{}` has no attribute `{attr}`, one of the names this may be", self.show(object_ty)),
            at,
          ));
        }
        self.read_named(object, object_ty, attr)
      })
      .collect();
    Ty::union(read)
  }

  /// `getattr(object, name)` with no default, `object` the first parameter of the function being
  /// defined and `name` one of `names`: noted as a read of each (see `FunctionInfo::read_by_name`).
  fn note_read_by_name(&mut self, object: ExprId, names: &[String], at: diagnostics::TextRange) {
    let Expr::Name(first) = &self.module.exprs[object] else {
      return;
    };
    let caught = self.raising.catching.iter().any(|frame| frame.catches.catches(Rule::MissingAttribute));
    let Some(ctx) = self.fn_stack.last_mut() else {
      return;
    };
    if caught || ctx.func.is_none() || ctx.params.first() != Some(first) || !self.scope.is_open_param(first) {
      return;
    }
    for name in names.iter().filter(|name| !crate::infer::is_dunder(name)) {
      if !ctx.read_by_name.contains(&(name.clone(), at)) {
        ctx.read_by_name.push((name.clone(), at));
      }
    }
  }

  /// `getattr(Class, name)`, the name not known: some attribute of the class. Reading it does
  /// not change the class, but what it gives may be used anywhere: a method may be called, and
  /// an object changed. `None` for a class whose attributes are not known this way.
  /// `getattr(object, attr, default)`, `object` holding `object_ty`: what `object.attr` reads
  /// if the object has it, the default if it certainly does not, and either when that is not
  /// known. A property's getter may raise `AttributeError`, which gives the default too.
  /// Each of several objects is asked on its own (`getattr(meta, "database", None)`, where
  /// `meta` is a class or `None`).
  fn getattr_or(&mut self, object: ExprId, object_ty: &Ty, attr: &str, default_ty: &Ty) -> Ty {
    let members = match object_ty {
      Ty::Union(members) => members.to_vec(),
      object_ty => vec![object_ty.clone()],
    };
    self.on_path_of_each(members, |this, member| {
      let has = if this.property_getter(member, attr).is_some() {
        None
      } else {
        this.has_attribute(member, attr)
      };
      match has {
        Some(true) => this.read_named(object, member, attr),
        Some(false) => {
          // Asking is reading: it runs the hooks a read would.
          this.used_through(member, &["__getattr__", "__getattribute__"]);
          default_ty.clone()
        }
        // Not there as defined, but given something under the name elsewhere, on something
        // not `self` that may be this: what it was given, or the default.
        None if let Some(given) = this.given_elsewhere(member, attr) => given.join(default_ty),
        None => {
          let read = this.going_on_if_raised(|this| this.read_named(object, member, attr));
          read.join(default_ty)
        }
      }
    })
  }

  /// What `getattr(object, name)` gives under a name not known, where `object` is a class or a
  /// module of the project: some attribute of it (see [`TyCheck::any_class_attribute`] and
  /// [`TyCheck::any_module_attribute`]). `None` for anything else.
  fn any_attribute(&mut self, object_ty: &Ty) -> Option<Ty> {
    match self.load(object_ty) {
      Ty::Class { id, .. } => self.any_class_attribute(id),
      Ty::Module(name) => {
        let module = self.index.module(&name)?;
        Some(self.any_module_attribute(module, &mut Vec::new()))
      }
      _ => None,
    }
  }

  /// Some variable of module `module`, read under a name not known (3.3.2: a module's
  /// attributes are its names): what it is is not known, and what each holds may be called
  /// or changed from now on, as for what a class holds. Its names stay bound to what they
  /// are: a read does not rebind them. A submodule among them, the same; `seen` are the
  /// modules already handled.
  fn any_module_attribute(&mut self, module: usize, seen: &mut Vec<usize>) -> Ty {
    if seen.contains(&module) {
      return Ty::External;
    }
    seen.push(module);
    let held: Vec<Ty> = self.scope.module_variables(module).into_values().collect();
    for ty in held {
      match &ty {
        Ty::Function { .. } | Ty::Descriptor(..) => {
          let mut functions = Vec::new();
          ty.functions(&mut functions);
          for function in functions {
            self.release_function(function);
          }
        }
        // A class: its methods, and its metaclass's, which run where it is called or
        // subclassed.
        Ty::Class { id, .. } => {
          let mut methods = self.methods_of(*id);
          if let Some(metaclass) = self.classes[*id].metaclass {
            methods.extend(self.methods_of(metaclass));
          }
          for method in methods {
            self.release_function(method);
          }
        }
        Ty::Module(name) => {
          if let Some(submodule) = self.index.module(name) {
            self.any_module_attribute(submodule, seen);
          }
        }
        _ => self.escape(&ty),
      }
    }
    Ty::External
  }

  fn any_class_attribute(&mut self, id: usize) -> Option<Ty> {
    let info = &self.classes[id];
    if info.construction_unknown || info.reads_hooked {
      return None;
    }
    let held: Vec<Ty> = info
      .mro
      .iter()
      .flat_map(|class| self.classes[*class].attrs.values())
      .cloned()
      .collect();
    for ty in held {
      match &ty {
        Ty::Function { .. } | Ty::Descriptor(..) => {
          let mut functions = Vec::new();
          ty.functions(&mut functions);
          for function in functions {
            self.release_function(function);
          }
        }
        // A class read out is not changed by being read: its methods may be called, as it
        // may be, from now on.
        Ty::Class { id, .. } => {
          for method in self.methods_of(*id) {
            self.release_function(method);
          }
        }
        _ => self.escape(&ty),
      }
    }
    Some(Ty::External)
  }
}
