//! What annotations declare (PEP 484): the type each names, objects of it, and whether a value is one.

use crate::ty::SetKind;
use super::*;

impl<'m> TyCheck<'m> {
  /// `target: T`, in a class body or on `self` in a method: instances of the class are
  /// declared to have the attribute.
  pub(super) fn declare_attribute(&mut self, target: &AssignTarget, annotation: &Annotation) {
    let (class, attr) = match target {
      AssignTarget::Name(name) if self.scope.in_class_body() => {
        (self.class_stack.last().copied(), name)
      }
      AssignTarget::Attribute { object, attr } => {
        let method = self.fn_stack.last().and_then(|ctx| ctx.func);
        let class = method.and_then(|method| {
          let first = self.def(method).params.first()?;
          let on_self =
            matches!(&self.module.exprs[*object], Expr::Name(name) if *name == first.name);
          self.functions[method].class.filter(|_| on_self)
        });
        (class, attr)
      }
      _ => return,
    };
    // A bare `Final` or `ClassVar` declares no type: the value assigned gives it (PEP 591).
    let bare = match annotation {
      Annotation::Name(name) | Annotation::Qualified(name) => matches!(hir::last(name), "Final" | "ClassVar"),
      _ => false,
    };
    if let Some(class) = class
      && !bare
    {
      let declared = (self.current, annotation.clone());
      match target {
        AssignTarget::Name(_) => self.classes[class].declared_in_body.insert(attr.clone()),
        _ => self.classes[class].declared_in_body.remove(attr),
      };
      self.classes[class].declared.insert(attr.clone(), declared);
    }
  }

  /// `*args` and `**kwargs` of `def`, checked on its own. `**kwargs`: a new dict of the keyword arguments no other
  /// parameter takes (8.7), whose keys are strings and whose entries are not known. Nothing else
  /// holds it when the body starts.
  pub(super) fn fresh_star_params(&mut self, def: &FunctionDef, frame: &mut Frame) {
    // `*args` is a tuple of the excess positional arguments (8.7), however many there are.
    if let Some(vararg) = &def.vararg {
      frame.vars.insert(vararg.as_str().into(), Ty::TupleOf(Box::new(Ty::External)));
    }
    if let Some(kwarg) = &def.kwarg {
      let mapping = self.scope.heap.alloc(Ty::dict(Ty::Str(None), Ty::External));
      frame.vars.insert(kwarg.as_str().into(), mapping);
    }
  }

  /// A value that an annotation says is of type `ty`, taken on trust: put in the store, with
  /// each instance in it given the attributes its class declares.
  ///
  /// A class may declare an attribute of its own type (`next: "Node"`), so what is inside an
  /// object is gone into a few levels only, and past them left for whoever reads it to find
  /// unknown. Classes that declare many attributes of one another's types multiply at each level,
  /// so it is also only as many levels as make a value of no more than [`MAX_TYPE_SIZE`]: whole
  /// levels, so that what is known does not depend on the order attributes are declared in. The
  /// first, what the object itself is declared to have, is always there.
  pub(super) fn declared_value(&mut self, ty: &Ty) -> Ty {
    const MAX_DEPTH: usize = 3;
    let levels = (2..=MAX_DEPTH)
      .rev()
      .find(|levels| self.declared_fits(ty, 0, *levels, &mut { MAX_TYPE_SIZE }))
      .unwrap_or(1);
    self.declared_value_at(ty, 0, levels)
  }

  /// Whether what [`TyCheck::declared_value_at`] makes of `ty` is of no more than `left` types,
  /// from which each is taken.
  pub(super) fn declared_fits(&self, ty: &Ty, depth: usize, levels: usize, left: &mut usize) -> bool {
    let Some(rest) = left.checked_sub(1) else {
      return false;
    };
    *left = rest;
    match ty {
      Ty::Instance { class, .. } => {
        depth >= levels
          || self
            .attributes_declared_now(*class)
            .iter()
            .filter(|(attr, _)| self.declares_inside(attr, depth))
            .all(|(_, attr_ty)| self.declared_fits(attr_ty, depth + 1, levels, left))
      }
      Ty::Union(members) => members.iter().all(|member| self.declared_fits(member, depth, levels, left)),
      Ty::List(element, _) | Ty::Set(_, element, _) => self.declared_fits(element, depth + 1, levels, left),
      Ty::Dict { key, value, .. } => {
        self.declared_fits(key, depth + 1, levels, left) && self.declared_fits(value, depth + 1, levels, left)
      }
      Ty::Tuple(items) => items.iter().all(|item| self.declared_fits(item, depth + 1, levels, left)),
      _ => true,
    }
  }

  /// Whether an object `depth` levels inside a declared value is given `attr`, which its class
  /// declares. What an object inside a parameter has, only where this module reads it: all of it,
  /// three deep, is most of the work for a class that declares many.
  pub(super) fn declares_inside(&self, attr: &str, depth: usize) -> bool {
    depth == 0 || !self.declared.now || self.reads_attribute(attr)
  }

  /// Whether the module being checked reads `attr` from anything, as written.
  pub(super) fn reads_attribute(&self, attr: &str) -> bool {
    self.names.attributes_read[self.current]
      .get_or_init(|| {
        let exprs = self.module.exprs.iter();
        exprs
          .filter_map(|(_, expr)| match expr {
            Expr::Attribute { attr, .. } => Some(attr.clone()),
            _ => None,
          })
          .collect()
      })
      .contains(attr)
  }

  /// [`TyCheck::declared_value`], `depth` levels inside it, of the `levels` that are gone into.
  pub(super) fn declared_value_at(&mut self, ty: &Ty, depth: usize, levels: usize) -> Ty {
    match ty {
      Ty::Instance {
        class,
        name,
        attrs,
        partial,
      } => {
        let mut attrs = attrs.clone();
        if depth < levels {
          for (attr, attr_ty) in self.attributes_declared(*class).iter() {
            if self.declares_inside(attr, depth) {
              if self.declared.attributes_made.borrow().contains(&(*class, attr.clone())) {
                self.declared.held_made.set(true);
              }
              attrs.insert(attr.clone(), self.declared_value_at(attr_ty, depth + 1, levels));
            }
          }
        }
        self.scope.heap.attach_declared(&Ty::Instance {
          class: *class,
          name: name.clone(),
          attrs,
          partial: *partial,
        })
      }
      Ty::Union(members) => Ty::Union(
        members
          .iter()
          .map(|member| self.declared_value_at(member, depth, levels))
          .collect(),
      ),
      Ty::List(element, _) => {
        let element = self.declared_value_at(element, depth + 1, levels);
        self
          .scope
          .heap
          .attach_declared(&Ty::List(Box::new(element), None))
      }
      Ty::Set(kind, element, _) => {
        let element = self.declared_value_at(element, depth + 1, levels);
        self.scope.heap.attach_declared(&Ty::Set(*kind, Box::new(element), None))
      }
      Ty::Dict { key, value, .. } => {
        let key = Box::new(self.declared_value_at(key, depth + 1, levels));
        let value = Box::new(self.declared_value_at(value, depth + 1, levels));
        let entries = None;
        self.scope.heap.attach_declared(&Ty::Dict {
          key,
          value,
          entries,
          known: None,
        })
      }
      Ty::Tuple(items) => Ty::Tuple(
        items
          .iter()
          .map(|item| self.declared_value_at(item, depth + 1, levels))
          .collect(),
      )
      .declared(),
      other => self.scope.heap.attach_declared(other),
    }
  }

  /// The type annotation `annotation` declares, read in module `module`. `Unknown` for what
  /// is not read, or names something that is not known there (yet).
  pub(super) fn resolve(&self, module: usize, annotation: &Annotation) -> Ty {
    self.resolve_at(Some(module), annotation)
  }

  /// [`TyCheck::resolve`], for an annotation written in `module`, or in a stub with `None`:
  /// there, a name that is not a builtin type or one from `typing` says nothing.
  pub(super) fn resolve_at(&self, module: Option<usize>, annotation: &Annotation) -> Ty {
    let class = |name: &str| self.class_named_in(module?, name);
    match annotation {
      Annotation::None => Ty::None,
      Annotation::Union(members) => {
        // Kept apart: joined as values on two paths would be, a list of strings or of numbers is
        // a list of either.
        let mut each: Vec<Ty> = Vec::new();
        for member in members {
          let ty = self.resolve_at(module, member);
          let members = match ty {
            Ty::Union(members) => members.into_vec(),
            ty => vec![ty],
          };
          for ty in members {
            if !each.contains(&ty) {
              each.push(ty);
            }
          }
        }
        match each.len() {
          _ if each.contains(&Ty::External) => Ty::External,
          1 => each.remove(0),
          _ => Ty::Union(each.into()),
        }
      }
      Annotation::Literal(values) => {
        let mut members: Vec<Ty> = values
          .iter()
          .map(|value| match value {
            LiteralValue::Int(value) => Ty::Int(Some(*value)),
            LiteralValue::Str(value) => Ty::Str(Some(value.clone().into())),
            LiteralValue::Bool(value) => Ty::Bool(Some(*value)),
            LiteralValue::None => Ty::None,
          })
          .collect();
        // Kept apart: joined as values on two paths would be, `"r"` and `"w"` are any `str`.
        match members.len() {
          1 => members.remove(0),
          _ => Ty::Union(members.into()),
        }
      }
      Annotation::List(_) | Annotation::Ellipsis | Annotation::Unknown => Ty::External,
      Annotation::Name(name) => match module.and_then(|module| self.resolve_alias(module, name)) {
        Some(aliased) => aliased,
        None => class(name).unwrap_or_else(|| self.resolve_builtin(name)),
      },
      Annotation::Qualified(name) => match module {
        // `module.Alias`, a type alias of a module of the project.
        Some(module)
          if let Some((holder, short)) = name.rsplit_once('.')
            && let Some(Ty::Module(holder)) = self.named_holder(module, holder)
            && let Some(holder) = self.index.module(&holder)
            && let Some(aliased) = self.resolve_alias(holder, short) =>
        {
          aliased
        }
        Some(module) => self.resolve_qualified(module, name),
        None => self.resolve_builtin(hir::last(name)),
      },
      Annotation::Generic(name, arguments) => {
        let mut name = name.as_str();
        let found = match (module, name.rsplit_once('.')) {
          (Some(module), Some((holder, short))) => match self.named_holder(module, holder) {
            Some(Ty::Module(holder)) if hir::TYPING_MODULES.contains(&&*holder) => {
              name = short;
              None
            }
            _ => Some(self.resolve_qualified(module, name)),
          },
          _ => class(name),
        };
        if let Some(found) = found {
          return match found {
            Ty::StubInstance(stub, _) => Ty::StubInstance(
              stub,
              arguments
                .iter()
                .map(|argument| self.resolve_at(module, argument))
                .collect(),
            ),
            found => found,
          };
        }
        self
          .resolve_generic(name, arguments, &|argument| {
            self.resolve_at(module, argument)
          })
          .unwrap_or(Ty::External)
      }
    }
  }

  /// What `name` says as an annotation in `module` where it is a type alias (see
  /// [`TyCheck::type_alias`]): what the alias says, read where it is defined. `None` where it is
  /// not one.
  pub(super) fn resolve_alias(&self, module: usize, name: &str) -> Option<Ty> {
    // An alias may name itself, or one that names it.
    const MAX_ALIASES: u32 = 8;
    let (at, annotation) = self.type_alias(module, name)?;
    if self.alias_depth.get() >= MAX_ALIASES {
      return Some(Ty::External);
    }
    self.alias_depth.set(self.alias_depth.get() + 1);
    let aliased = self.resolve_at(Some(at), annotation);
    self.alias_depth.set(self.alias_depth.get() - 1);
    Some(aliased)
  }

  /// What `name`, a module-level name of `module`, says as an annotation: an object of the class it
  /// holds, or `Unknown` for anything else it holds. `None` where nothing known is under the name,
  /// which is then read by itself (`List`).
  pub(super) fn class_named_in(&self, module: usize, name: &str) -> Option<Ty> {
    // The annotation is evaluated where it is written, with what the name means there and
    // then. That is the class the module has under the name now only if nothing else is
    // ever bound to the name, in the module or in a class or function in it.
    let bound_once = || {
      let module = &self.modules[module];
      !module.rebound_names.iter().any(|n| n == name)
        && !module.nested_bound_names.iter().any(|n| n == name)
    };
    // A class of `typing` (or `collections.abc`) that is not one of its IO classes is read by its
    // name (`Sequence[int]`), as `typing` describes it: by what a value has.
    let typing_form = |class: &Ty| {
      matches!(class, Ty::Stub(stub) if ["typing.", "typing_extensions.", "collections.abc."]
        .iter()
        .any(|prefix| stub.name.strip_prefix(prefix).is_some_and(|name| !IO_CLASSES.contains(&name))))
    };
    // What a type checker is told the name is comes first, whatever the program has under it.
    match self.type_only(module, name) {
      Some(class) if typing_form(&class) => return None,
      Some(class @ (Ty::Class { .. } | Ty::Stub(_))) => return Some(self.object_declared_of(&class)),
      Some(Ty::External) | None => {}
      Some(_) => return Some(Ty::External),
    }
    match self.scope.module_variable(module, name)? {
      class if typing_form(class) && bound_once() => None,
      class @ (Ty::Class { .. } | Ty::Stub(_)) if bound_once() => Some(self.object_declared_of(class)),
      // Imported from somewhere that is not followed, as `List` is from `typing`: read by
      // its name.
      Ty::External => None,
      // The name means something else in this module than it does in `typing`.
      _ => Some(Ty::External),
    }
  }

  /// An object of `class`, as an annotation that names it declares.
  pub(super) fn object_declared_of(&self, class: &Ty) -> Ty {
    match class {
      Ty::Class { id, name } => Ty::Instance {
        class: *id,
        name: name.clone(),
        attrs: IndexMap::default().into(),
        partial: true,
      },
      // What a class of `typing` describes is told by what a value has, not by its class.
      Ty::Stub(stub) if stub.name.strip_prefix("typing.").is_some_and(|name| !IO_CLASSES.contains(&name)) => Ty::External,
      Ty::Stub(stub) if self.stdlib.makes_instances_of(stub.id) => match stub.name.strip_prefix("builtins.") {
        Some("object" | "type") => Ty::External,
        // One held as a value of its own kind.
        Some(name) => match self.resolve_builtin(name) {
          Ty::External => Ty::StubInstance(stub.clone(), Vec::new()),
          known => known,
        },
        None => Ty::StubInstance(stub.clone(), Vec::new()),
      },
      _ => Ty::External,
    }
  }

  /// Where `expr` is `C[item]`, and `C` a class that leaves it to `typing`, or to the builtin, what
  /// that gives: an alias, which stands for `C` where it is listed as a base, by its
  /// `__mro_entries__` (3.3.3.2), and where it is called. `C`, with where it is written, both it
  /// and the item evaluated; `None`, with nothing evaluated, for anything else.
  pub(super) fn subscripted_class(&mut self, expr: ExprId) -> Option<(ExprId, Ty)> {
    let Expr::Subscript { object, index } = &self.module.exprs[expr] else {
      return None;
    };
    let (object, index) = (*object, *index);
    let gives_alias = match self.peek_value(object).or_else(|| self.peek_class(object))? {
      Ty::Class { id, .. } => self.subscripts_as_generic(id),
      // All of those that can be subscripted give one. So does each generic class `typing` has a
      // name for (`Mapping`), whose stub does not say that it can be.
      Ty::Stub(stub) => {
        stub.name.starts_with("typing.") || self.stdlib.class_defines(stub.id, "__class_getitem__").is_some()
      }
      _ => false,
    };
    if !gives_alias {
      return None;
    }
    let class = self.infer_expr(object);
    self.infer_expr(index);
    Some((object, class))
  }

  /// Whether `Generic` is among the bases class `class` lists.
  pub(super) fn lists_generic(&self, class: usize) -> bool {
    let listed = self.classes[class].library_bases.iter().flatten();
    listed
      .copied()
      .any(|id| self.library_base(self.stdlib.get(id).name()) == Some(library::Base::Generic))
  }

  /// Whether subscripting class `class` gives an alias of it, if anything: no class of the
  /// project it is or inherits from says what it gives, nor its metaclass, nor may one not known.
  pub(super) fn subscripts_as_generic(&self, class: usize) -> bool {
    let info = &self.classes[class];
    let known = |base: &usize| {
      let base = &self.classes[*base];
      base.library_bases.is_some() && !base.replaced && !base.set_by_name
    };
    let lacks_getitem = |id: u32| self.stdlib.class_defines(id, "__getitem__") == Some(false);
    info.mro.iter().all(known)
      && self.class_attribute_through(class, "__class_getitem__", true).is_none()
      && match &info.made_by {
        Some(Ty::Class { id, .. }) => {
          self.class_attribute(*id, "__getitem__").is_none()
            && self.classes[*id].mro.iter().all(|base| {
              let listed = self.classes[*base].library_bases.iter().flatten();
              known(base) && listed.copied().all(lacks_getitem)
            })
        }
        Some(Ty::Stub(stub)) => lacks_getitem(stub.id),
        _ => false,
      }
  }

  /// What `holder`, a module written out (`nodes`, `collections.abc`), is in `module`.
  pub(super) fn named_holder(&self, module: usize, holder: &str) -> Option<Ty> {
    let mut parts = holder.split('.');
    let first = parts.next()?;
    let mut held = self
      .type_only(module, first)
      .or_else(|| self.scope.module_variable(module, first).cloned())?;
    for part in parts {
      held = self.lookup_attribute(&held, part)?;
    }
    Some(held)
  }

  /// What `name`, written with the modules it is reached through (`nodes.List`,
  /// `asyncio.StreamWriter`), says as an annotation in `module`.
  pub(super) fn resolve_qualified(&self, module: usize, name: &str) -> Ty {
    let Some((holder, class)) = name.rsplit_once('.') else {
      return self.resolve_builtin(name);
    };
    match self.named_holder(module, holder) {
      Some(Ty::Module(holder)) => match self.index.module(&holder) {
        Some(holder) => self
          .class_named_in(holder, class)
          .unwrap_or(Ty::External),
        None if &*holder == "builtins" || hir::TYPING_MODULES.contains(&&*holder) => {
          self.resolve_builtin(class)
        }
        None => match self.lookup_attribute(&Ty::Module(holder), class) {
          Some(class) => self.object_declared_of(&class),
          None => Ty::External,
        },
      },
      _ => Ty::External,
    }
  }

  /// What generic `name` with `arguments` means as an annotation, when it is one of the
  /// builtin or `typing` ones read here, each argument read by `each`.
  pub(super) fn resolve_generic(
    &self,
    name: &str,
    arguments: &[Annotation],
    each: &dyn Fn(&Annotation) -> Ty,
  ) -> Option<Ty> {
    let boxed = |ty: Ty| Box::new(ty);
    let argument = |index: usize| arguments.get(index).map_or(Ty::External, each);
    Some(match name {
      "list" | "List" => Ty::List(boxed(argument(0)), None),
      "set" | "Set" => Ty::Set(SetKind::Set, boxed(argument(0)), None),
      "frozenset" | "FrozenSet" => Ty::Set(SetKind::Frozen, boxed(argument(0)), None),
      "dict" | "Dict" => Ty::dict(argument(0), argument(1)),
      // `tuple[int, ...]` is of any length, which a tuple type here is not.
      // So is `tuple[*Ts]`, also written `tuple[Unpack[Ts]]` (PEP 646).
      "tuple" | "Tuple"
        if arguments.iter().any(|argument| match argument {
          Annotation::Ellipsis | Annotation::Unknown => true,
          Annotation::Generic(name, _) => hir::last(name) == "Unpack",
          _ => false,
        }) =>
      {
        Ty::External
      }
      "tuple" | "Tuple" => Ty::Tuple(arguments.iter().map(each).collect()),
      "Optional" => Ty::union([argument(0), Ty::None]),
      "Union" => Ty::union((0..arguments.len()).map(argument)),
      "Callable" => Ty::Callable {
        params: match arguments.first() {
          Some(Annotation::List(params)) => Some(params.iter().map(each).collect()),
          _ => None,
        },
        keywords: Vec::new(),
        ret: boxed(argument(1)),
      },
      "Iterable" | "Sequence" | "Collection" => Ty::Iterable(boxed(argument(0))),
      "Iterator" | "Generator" => Ty::Iterator(boxed(argument(0))),
      "IO" => self.stub_class_object("typing", name, vec![argument(0)]),
      // The aliases `typing` keeps of the classes of `collections` (PEP 585).
      "Deque" => self.stub_class_object("collections", "deque", vec![argument(0)]),
      "DefaultDict" => self.stub_class_object("collections", "defaultdict", vec![argument(0), argument(1)]),
      "OrderedDict" => self.stub_class_object("collections", "OrderedDict", vec![argument(0), argument(1)]),
      "Counter" => self.stub_class_object("collections", "Counter", vec![argument(0)]),
      "ChainMap" => self.stub_class_object("collections", "ChainMap", vec![argument(0), argument(1)]),
      // Qualifiers of what they are given: what is declared is that (PEP 591, PEP 526, PEP 593,
      // PEP 655, PEP 705).
      "Final" | "ClassVar" | "Annotated" | "Required" | "NotRequired" | "ReadOnly" => argument(0),
      _ => return None,
    })
  }

  /// What a name that is not a class of the module means as an annotation.
  pub(super) fn resolve_builtin(&self, name: &str) -> Ty {
    let boxed = |ty: Ty| Box::new(ty);
    match name {
      "int" => Ty::Int(None),
      // As PEP 484 has it, an `int` will do where a `float` is declared.
      "float" => Ty::union([Ty::Float(None), Ty::Int(None)]),
      // `typing.LiteralString`: a `str` written out, or made of ones that were.
      "str" | "LiteralString" => Ty::Str(None),
      "bool" => Ty::Bool(None),
      "list" | "List" => Ty::List(boxed(Ty::External), None),
      "set" | "Set" => Ty::Set(SetKind::Set, boxed(Ty::External), None),
      "frozenset" | "FrozenSet" => Ty::Set(SetKind::Frozen, boxed(Ty::External), None),
      "dict" | "Dict" => Ty::dict(Ty::External, Ty::External),
      "Callable" => Ty::Callable {
        params: None,
        keywords: Vec::new(),
        ret: boxed(Ty::External),
      },
      "Iterable" | "Sequence" | "Collection" => Ty::Iterable(boxed(Ty::External)),
      "Iterator" | "Generator" => Ty::Iterator(boxed(Ty::External)),
      name if IO_CLASSES.contains(&name) => self.stub_class_object("typing", name, Vec::new()),
      // Any other builtin class (`bytes`, `complex`): an object of it, as its stub declares it.
      name => self.stub_class_object("builtins", name, Vec::new()),
    }
  }

  /// Whether no value of type `actual` is of the declared type `declared`: each thing it
  /// may be fails to be, and so does each thing a collection may hold. What a function
  /// returns is the join of its paths, some of which may never be taken together, so only
  /// this much is said against it.
  pub(super) fn fits_nowhere(&self, actual: &Ty, declared: &Ty) -> bool {
    let (actual, _) = actual.undeclared();
    if let Ty::Union(members) = actual {
      return members
        .iter()
        .all(|member| self.fits_nowhere(member, declared));
    }
    match (self.scope.heap.load(actual), declared) {
      (Ty::List(element, _), Ty::List(wanted, _)) | (Ty::Set(_, element, _), Ty::Set(_, wanted, _)) => {
        *element != Ty::Never && self.fits_nowhere(&element, wanted)
      }
      (
        Ty::Dict { key, value, .. },
        Ty::Dict {
          key: wanted_key,
          value: wanted_value,
          ..
        },
      ) => {
        *key != Ty::Never
          && (self.fits_nowhere(&key, wanted_key) || self.fits_nowhere(&value, wanted_value))
      }
      _ => self.fits(actual, declared) == Some(false),
    }
  }

  /// Whether a value of type `actual` is of the declared type `declared`, when that is
  /// certain either way.
  pub(super) fn fits(&self, actual: &Ty, declared: &Ty) -> Option<bool> {
    let (actual, _) = actual.undeclared();
    // A lost value may be anything: whether it fits is not known.
    if actual.is_lost() {
      return None;
    }
    // A value that may be several things must be acceptable as each of them.
    if let Ty::Union(members) = actual {
      let fits: Vec<Option<bool>> = members
        .iter()
        .map(|member| self.fits(member, declared))
        .collect();
      return if fits.contains(&Some(false)) {
        Some(false)
      } else if fits.iter().all(|fit| *fit == Some(true)) {
        Some(true)
      } else {
        None
      };
    }
    // It has to be one of the things it may be declared as.
    if let Ty::Union(alternatives) = declared {
      let fits: Vec<Option<bool>> = alternatives
        .iter()
        .map(|alternative| self.fits(actual, alternative))
        .collect();
      return if fits.contains(&Some(true)) {
        Some(true)
      } else if fits.iter().all(|fit| *fit == Some(false)) {
        // A list of one of them on each of several paths is held as a list of any of them.
        let one_of_several = match self.scope.heap.load(actual) {
          Ty::List(element, _) => match *element {
            Ty::Union(members) => members.into_iter().map(|one| Ty::List(Box::new(one), None)).collect(),
            _ => Vec::new(),
          },
          _ => Vec::new(),
        };
        let fits_somewhere = |one: &Ty| alternatives.iter().any(|alternative| self.fits(one, alternative) != Some(false));
        match !one_of_several.is_empty() && one_of_several.iter().all(fits_somewhere) {
          true => None,
          false => Some(false),
        }
      } else {
        None
      };
    }
    let held = self.scope.heap.load(actual);
    // What kind of thing it certainly is; `None` when that is not known.
    let definite = match &held {
      Ty::Instance { class, .. } => !self.is_opaque(*class),
      Ty::Int(_)
      | Ty::Float(_)
      | Ty::Str(_) | Ty::StrAround(_)
      | Ty::Bool(_)
      | Ty::None
      | Ty::List(_, _)
      | Ty::Set(..)
      | Ty::Dict { .. }
      | Ty::Tuple(_)
      | Ty::TupleOf(_)
      | Ty::Function { .. }
      | Ty::BoundMethod { .. } => true,
      _ => false,
    };
    let otherwise = definite.then_some(false);
    match (declared, &held) {
      (Ty::External | Ty::Error, _) => None,
      // A class of the standard library may be one other classes are registered with, or that
      // others do as well as (`os.PathLike`): only `None` is certainly not of it.
      (Ty::StubInstance(wanted, _), Ty::StubInstance(stub, _))
        if wanted.id == stub.id || self.stdlib.inherits(stub.id, wanted.id) =>
      {
        Some(true)
      }
      (Ty::StubInstance(..), Ty::None) => Some(false),
      (Ty::StubInstance(..), _) => None,
      // A literal: the value itself has to match, when it is known.
      (Ty::Int(Some(wanted)), Ty::Int(Some(value))) => Some(wanted == value),
      (Ty::Str(Some(wanted)), Ty::Str(Some(value))) => Some(wanted == value),
      // Text known to start and end otherwise than the literal is not it.
      (Ty::Str(Some(wanted)), Ty::StrAround(around)) => {
        (!wanted.starts_with(&around.start) || !wanted.ends_with(&around.end)).then_some(false)
      }
      (Ty::Bool(Some(wanted)), Ty::Bool(Some(value))) => Some(wanted == value),
      (Ty::Int(Some(_)), Ty::Int(None) | Ty::Bool(_))
      | (Ty::Str(Some(_)), Ty::Str(None))
      | (Ty::Bool(Some(_)), Ty::Bool(None)) => None,
      (Ty::Int(None), Ty::Int(_) | Ty::Bool(_)) => Some(true),
      (Ty::Float(_), Ty::Float(_) | Ty::Int(_) | Ty::Bool(_)) => Some(true),
      (Ty::Str(None), Ty::Str(_) | Ty::StrAround(_)) => Some(true),
      (Ty::Bool(None), Ty::Bool(_)) => Some(true),
      (Ty::None, Ty::None) => Some(true),
      // A class with a base outside the project may be a protocol, which a value fits by what
      // it has, or accept as its own whatever it likes; and a value of such a class may
      // inherit from anything, `int` included.
      (Ty::Instance { class: wanted, .. }, _) if self.is_opaque(*wanted) => None,
      (Ty::Instance { class: wanted, .. }, Ty::Instance { class, .. }) => {
        self.is_subclass(*class, *wanted)
      }
      (Ty::List(wanted, _), Ty::List(element, _)) | (Ty::Set(_, wanted, _), Ty::Set(_, element, _)) => {
        match **element {
          Ty::Never => Some(true),
          _ => self.fits(element, wanted),
        }
      }
      (
        Ty::Dict { key, value, .. },
        Ty::Dict {
          key: held_key,
          value: held_value,
          ..
        },
      ) => match (&**held_key, &**held_value) {
        (Ty::Never, _) => Some(true),
        _ => match (self.fits(held_key, key), self.fits(held_value, value)) {
          (Some(false), _) | (_, Some(false)) => Some(false),
          (Some(true), Some(true)) => Some(true),
          _ => None,
        },
      },
      (Ty::Tuple(wanted), Ty::Tuple(items)) => {
        if wanted.len() != items.len() {
          return Some(false);
        }
        let fits: Vec<Option<bool>> = items
          .iter()
          .zip(wanted)
          .map(|(item, wanted)| self.fits(item, wanted))
          .collect();
        if fits.contains(&Some(false)) {
          Some(false)
        } else if fits.iter().all(|fit| *fit == Some(true)) {
          Some(true)
        } else {
          None
        }
      }
      (Ty::Callable { .. }, _) => match self.is_callable(actual) {
        Some(false) => Some(false),
        _ => None,
      },
      (Ty::Iterable(_) | Ty::Iterator(_), _) => match self.is_iterable(actual) {
        Some(false) => Some(false),
        _ => None,
      },
      _ => otherwise,
    }
  }

  /// The class this value is certainly an instance of. An object handed to code that is not
  /// followed may hold anything by now, but it is still of the class it was made as: what
  /// changes an object's class is assigning its `__class__`, and when the project does that
  /// anywhere, an object nothing is known about is not taken to be of any class.
  pub(super) fn class_of(&self, ty: &Ty) -> Option<usize> {
    match self.load(ty) {
      Ty::Instance { class, .. } => Some(class),
      Ty::External if !self.assigned.class_reassigned && !self.scope.heap.is_declared(ty) => match ty {
        Ty::Ref(ObjectRef {
          kind: ObjectKind::Instance(class),
          ..
        }) => Some(*class),
        _ => None,
      },
      _ => None,
    }
  }

  /// Whether what function `func` was inferred to require of its arguments still holds: no
  /// class its definition looked at has been changed since.
  pub(super) fn requirements_hold(&self, func: usize) -> bool {
    let info = &self.functions[func];
    info
      .relied_on
      .iter()
      .all(|(class, patches)| self.classes[*class].patches == *patches)
      && info
        .relied_on_functions
        .iter()
        .all(|function| !self.functions[*function].replaced)
  }
}
