//! `type::unset-attribute`: an attribute a method reads from `self`, or anything reads from an object
//! it made or `isinstance` found to be of the class, that no class the object may be of ever sets: not
//! the class, the classes it inherits from, nor any subclass in the project, in their bodies or
//! through `self` in their methods. Run on an object the program makes, the read raises
//! `AttributeError`. What code that is not there to be seen might set is no reason to doubt it, and
//! nor is what a library an object was handed to might. What the program itself was found to do is: it
//! ran the method on an object that had the attribute, sets attributes on such objects under names it
//! works out, or writes the name in a string, by which one may be given it; and then this is not
//! proven.

use std::collections::{BTreeSet, HashSet};

use diagnostics::{Diagnostic, Rule, TextRange};
use tycheck::{Analysis, Class, FuncId, Function, Ty};

use super::Findings;

pub(super) fn check(analysis: &Analysis<'_>, findings: &mut Findings) {
  let modules = analysis.modules();
  let probed: HashSet<&str> = modules
    .iter()
    .flat_map(|module| module.names.probed_attributes.iter().map(String::as_str))
    .collect();
  let probed_on_self: HashSet<&str> = modules
    .iter()
    .flat_map(|module| module.names.probed_on_self.iter().map(String::as_str))
    .collect();
  // What classes with a base not known at all set, in their bodies or through `self` in
  // their methods: any of them may be a subclass of any class here.
  let mut set_by_unknown: HashSet<String> = HashSet::new();
  let unknown = analysis.classes().filter(|class| class.has_unknown_base());
  // What the others it inherits from set, the unknown one's methods find too
  // (`class Made(mixin, Base)`).
  for class in unknown.flat_map(|class| class.mro()) {
    set_by_unknown.extend(class.attributes().map(|(name, _)| name.to_string()));
    set_by_unknown.extend(class.declares().map(str::to_string));
    set_by_unknown.extend(class.methods().flat_map(|method| method.on_self().stores.iter().cloned()));
  }
  // Methods some class holds that is not of the family of the one they are written in
  // (`go = Other.go` in its body).
  let holders: HashSet<usize> = analysis
    .classes()
    .flat_map(|class| class.attributes().map(move |(_, value)| (class, value)))
    .filter_map(|(class, value)| match value {
      Ty::Function { id, .. } => {
        let written_in = analysis.function(*id).class()?;
        let inherits = class.mro().any(|member| member.id == written_in.id);
        (!inherits).then_some(*id)
      }
      _ => None,
    })
    .collect();
  // Where the project puts an object in another class (`x.__class__ = C`), or makes classes of
  // bases it works out (`type(name, (cls, base), {})`), an object may have what any class gives.
  let made_from = classes_made_from(analysis);
  let of_any_class = analysis.reassigns_classes() || made_from.is_none();
  let made_from = made_from.unwrap_or_default();
  let given_by_any: HashSet<String> = match of_any_class || !made_from.is_empty() {
    true => analysis.classes().flat_map(|class| given_by(analysis, class)).collect(),
    false => HashSet::new(),
  };
  let sets_by_name_unseen = analysis.sets_by_name_unseen();
  // One the program makes objects of is complete as it is, whatever it inherits that is left to write.
  let called = analysis.classes_called();
  let lacks_a_method = |class: Class<'_>| !called.contains(&class.id) && lacks_a_method(class);
  let is_whole = |class: Class<'_>| !lacks_a_method(class) && is_whole(class);
  let mut seen = HashSet::new();
  for class in analysis.classes().filter(|class| class.methods().next().is_some()) {
    // Every class the object may be of, and every class each of those inherits from.
    let family: BTreeSet<usize> = class
      .subclasses()
      .flat_map(|subclass| subclass.mro().map(|member| member.id))
      .collect();
    let family = || family.iter().map(|member| analysis.class(*member));
    // Where every class of the family is seen whole, any object of it will do. Otherwise it takes a
    // class that is: a method runs on an object that was made, and what it finds there is what that
    // object's own classes give (3.3.2), whatever another of the family leaves to be written.
    let all_whole = !family().any(|member| completed_elsewhere(member) || gives_unseen(member))
      && !class.subclasses().any(lacks_a_method);
    let whole: Vec<Class<'_>> = match all_whole {
      true => Vec::new(),
      false => class.subclasses().filter(|class| is_whole(*class)).collect(),
    };
    if !all_whole && whole.is_empty() {
      continue;
    }
    // Another of them may answer for a name the others do not have, and be the one it is read on.
    let answered_by_some = !all_whole && family().any(gives_unseen);
    let made_with_others = of_any_class || class.subclasses().flat_map(Class::mro).any(|member| made_from.contains(member.name()));
    let mut set = set_by_unknown.clone();
    for member in family() {
      set.extend(given_by(analysis, member));
    }
    let mut reads = Vec::new();
    let runs = |method: &Function<'_>| all_whole || whole.iter().any(|class| finds(*class, method));
    for method in class.methods().filter(|method| method.takes_the_object() && runs(method)) {
      // `getattr(self, name)` reads the name as it is: Python mangles only names written out.
      let written_out = method.on_self().reads.iter().map(|(written, range)| (written, range, false));
      let worked_out = method.read_by_name().iter().map(|(name, range)| (name, range, true));
      reads.extend(written_out.chain(worked_out).map(|(written, range, by_name)| Read {
        module: method.module(),
        attr: if by_name { written.clone() } else { class.mangled(written) },
        written: written.as_str(),
        range: *range,
        method: Some(method.id),
        by_name,
      }));
    }
    // `obj.x`, where `obj = cls(...)` in a class method: read from an object of the class it is called on.
    for method in class.methods().filter(|method| {
      method.takes_the_class() && runs(method) && class.subclasses().all(Class::makes_its_objects)
    }) {
      let made_reads = method
        .on_self()
        .made_reads
        .iter()
        .filter(|(attr, _)| !probed.contains(attr.as_str()));
      reads.extend(made_reads.map(|(written, range)| Read {
        module: method.module(),
        attr: class.mangled(written),
        written,
        range: *range,
        method: Some(method.id),
        by_name: false,
      }));
    }
    // `other.x`, where `isinstance(other, C)`.
    let tested = analysis.read_of_tested(class.id).filter(|_| all_whole);
    reads.extend(tested.map(|(module, written, range)| Read {
      module,
      attr: written.to_string(),
      written,
      range,
      method: None,
      by_name: false,
    }));
    for read in reads {
      let attr = read.attr.as_str();
      if set.contains(attr)
        || probed_on_self.contains(attr)
        || family().any(|member| member.library_gives(attr))
        || analysis.sets_on_others(attr)
        || !seen.insert((read.module, read.range))
      {
        continue;
      }
      let message = format!("`{}` and its subclasses never set `{}`", class.name(), read.written);
      let doubt = if read.method.is_some() && analysis.answered_on_self(read.module, read.range) {
        Some("the method is called on an object that has it, or that is not known to be of this class")
      } else if sets_by_name_unseen || class.subclasses().any(|class| analysis.given_by_name(class.id, attr)) {
        Some("the project sets attributes on such an object under names that are worked out")
      } else if answered_by_some {
        Some("another class of the family may give its objects any name, and be the one this is read on")
      } else if made_with_others && given_by_any.contains(attr) {
        Some("the project makes classes with `type(...)` or assigns `__class__`, and another class sets it")
      } else if read.by_name {
        Some("the name is worked out, not written out: another may be read")
      } else if probed.contains(attr) {
        Some("the project asks whether some object has it, and may call the method only on one that does")
      } else if named_in_a_string(analysis, attr, class.has_no_room_for(attr)) {
        Some("the project writes the name in a string: an object may be given it by that name")
      } else if read.method.is_some_and(|method| holders.contains(&method)) {
        Some("a class that does not inherit from this one has the method too")
      } else {
        None
      };
      let finding = match doubt {
        Some(doubt) => Diagnostic::new(Rule::MaybeUnsetAttribute, message, read.range).with_note(doubt),
        None => {
          Diagnostic::new(Rule::UnsetAttribute, message, read.range).with_note("reading it raises `AttributeError`")
        }
      };
      findings.report(read.module, finding);
    }
  }
}

/// A read of an attribute of an object of some class of the project.
struct Read<'a> {
  module: usize,
  /// The name Python looks up, and as it is written.
  attr: String,
  written: &'a str,
  range: TextRange,
  /// The method that reads it from its own object, if one does.
  method: Option<FuncId>,
  /// Read by `getattr`, the name worked out.
  by_name: bool,
}

/// The names of the classes the project makes others from by calling `type(name, bases, namespace)`,
/// where each call writes out what they are; `None` if one does not, or if it makes one by
/// `types.new_class`: that may be made from any.
fn classes_made_from<'a>(analysis: &Analysis<'a>) -> Option<HashSet<&'a str>> {
  let classes: HashSet<&str> = analysis.classes().map(|class| class.name()).collect();
  let mut from = HashSet::new();
  for module in analysis.modules() {
    for (_, expr) in module.exprs.iter() {
      let hir::Expr::Call { callee, args, .. } = expr else {
        continue;
      };
      match &module.exprs[*callee] {
        hir::Expr::Name(name) if name == "type" && args.len() == 3 => {
          let hir::Expr::Tuple(bases) = &module.exprs[args[1]] else {
            return None;
          };
          for base in bases {
            match &module.exprs[*base] {
              hir::Expr::Name(name) if classes.contains(name.as_str()) => from.insert(name.as_str()),
              _ => return None,
            };
          }
        }
        hir::Expr::Name(name) | hir::Expr::Attribute { attr: name, .. } if name == "new_class" => return None,
        _ => {}
      }
    }
  }
  Some(from)
}

/// Whether some string the project writes names the attribute `attr`, as what sets one without
/// writing `object.name` does: it is the name (a key of a dict put in `__dict__`), or the option
/// `argparse` sets it for (`"--dry-run"`, `dry_run`); it reaches it through a dot (what `mock.patch`
/// is told to replace, a program given to `exec`); or it is split into names. One that only has the
/// word somewhere in it, as a docstring may, is not counted, nor is where a `__slots__` lists it, nor
/// a key something is looked up or deleted by (`options.pop("name", None)`, `del options["name"]`): that
/// gives none. Where no object has room for it (`no_room`), it takes one that reaches the class, through a dot.
fn named_in_a_string(analysis: &Analysis<'_>, attr: &str, no_room: bool) -> bool {
  let within = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
  let words = |text: &str| -> Vec<Option<char>> {
    text
      .match_indices(attr)
      .filter(|(at, _)| !within(text[at + attr.len()..].chars().next()))
      .map(|(at, _)| text[..at].chars().next_back())
      .filter(|before| !within(*before))
      .collect()
  };
  let names = |text: &str| {
    (!no_room && text.starts_with('-') && text.trim_start_matches('-').replace('-', "_") == attr)
      || words(text).contains(&Some('.'))
  };
  let exprs = || analysis.modules().iter().flat_map(|module| module.exprs.iter());
  let written = exprs().filter(|(_, expr)| matches!(expr, hir::Expr::Str(text) if text == attr)).count();
  let looked_up = analysis.modules().iter().enumerate().flat_map(|(at, module)| {
    let is_it = |key: &hir::ExprId| matches!(&module.exprs[*key], hir::Expr::Str(text) if text == attr);
    let keys = module.exprs.iter().filter_map(|(_, expr)| match expr {
      hir::Expr::Subscript { index, .. } => Some(*index),
      hir::Expr::Call { callee, args, .. } => match &module.exprs[*callee] {
        hir::Expr::Attribute { attr, .. } if matches!(attr.as_str(), "get" | "pop") => args.first().copied(),
        _ => None,
      },
      _ => None,
    });
    let keys = keys.chain(module.deleted_keys.iter().copied());
    keys.filter(is_it).map(move |key| (at, key))
  });
  let written = written - looked_up.collect::<HashSet<_>>().len();
  let slots = analysis.classes().filter(|class| class.slots().any(|slot| slot == attr)).count();
  if written > slots && !no_room {
    return true;
  }
  analysis.modules().iter().any(|module| {
    module.exprs.iter().any(|(_, expr)| match expr {
      hir::Expr::Str(text) => names(text),
      hir::Expr::FString(pieces) => pieces
        .iter()
        .any(|piece| matches!(piece, hir::FStringPiece::Text(text) if names(text))),
      hir::Expr::Attribute { object, attr: method } if method == "split" && !no_room => {
        matches!(&module.exprs[*object], hir::Expr::Str(text) if !words(text).is_empty())
      }
      _ => false,
    })
  })
}

/// Every name `class` gives its objects: in its body, or through `self` in its methods. Not one its
/// `__slots__` lists: that makes room for it, and reading it raises until something sets it (3.3.2.4).
fn given_by(analysis: &Analysis<'_>, class: Class<'_>) -> Vec<String> {
  let mut given: Vec<String> = Vec::new();
  // What a method reads before it sets it, it never gets to set on an object that has none, and
  // where every one that sets it does, no object ever has one (3.3.2): `if self.x is None: self.x =`.
  let gives = |method: Function<'_>| -> Vec<String> {
    let on_self = method.on_self();
    let read_first = |attr: &String| method.takes_the_object() && on_self.read_first.contains(attr);
    on_self.stores.iter().filter(|attr| !read_first(attr)).cloned().collect()
  };
  for (name, value) in class.attributes() {
    given.push(name.to_string());
    // A function of the module bound in the class body is a method too.
    if let Ty::Function { id, .. } = value {
      given.extend(gives(analysis.function(*id)));
    }
  }
  given.extend(class.declares().map(str::to_string));
  for method in class.methods() {
    given.extend(gives(method).iter().map(|attr| class.mangled(attr)));
  }
  given
}

/// Whether something else is meant to give objects of `class` attributes: it is a mixin, or a
/// decorator on its `__init__` may set anything (`@autoassign`).
fn completed_elsewhere(class: Class<'_>) -> bool {
  class.name().ends_with("Mixin")
    || class
      .methods()
      .any(|method| method.name() == "__init__" && method.definition().is_decorated)
}

/// Whether all that an object of `class` has is there to be seen: neither it nor a class it inherits
/// from may be given more. A mixin is not made on its own; a class that has one among its bases is.
fn is_whole(class: Class<'_>) -> bool {
  !completed_elsewhere(class)
    && !class
      .mro()
      .any(|member| gives_unseen(member) || (completed_elsewhere(member) && !member.name().ends_with("Mixin")))
}

/// Whether `method` is what an object of `class` has under its name.
fn finds(class: Class<'_>, method: &Function<'_>) -> bool {
  let holder = class
    .mro()
    .find(|member| member.holds(method.name()) || member.methods().any(|other| other.name() == method.name()));
  holder.is_some_and(|holder| holder.methods().any(|other| other.id == method.id))
}

/// Whether objects of `class` may be given attributes that are not listed.
fn gives_unseen(class: Class<'_>) -> bool {
  class.may_have_more() || class.methods().any(|method| method.on_self().dynamic)
}

/// Whether an object of `class` finds, through its MRO, a method left for a subclass to write:
/// the class is meant to be completed by another. Not one that writes every such method of the
/// classes it inherits from (peewee's `Node.__sql__`): an object of that class is complete as it
/// is. One that replaces a method a class further along writes does not count either: that says
/// the class does not support it (peewee's `Insert.where`), not that it is to be written. Nor does one
/// that no method the class has asks of its object, where the class writes others left by the same one:
/// it is finished, but for what it does not support.
fn lacks_a_method(class: Class<'_>) -> bool {
  let mro: Vec<Class<'_>> = class.mro().collect();
  let defines = |member: &Class<'_>, name: &str| {
    member.holds(name) || member.methods().any(|method| method.name() == name)
  };
  let writes = |member: &Class<'_>, name: &str| {
    defines(member, name)
      && !member
        .methods()
        .any(|method| method.name() == name && method.is_left_to_write())
  };
  let found = |name: &str| mro.iter().position(|other| defines(other, name));
  let asks = |name: &str| {
    let mut methods = mro.iter().flat_map(|member| member.methods());
    methods.any(|method| method.on_self().reads.iter().any(|(read, _)| read == name))
  };
  mro.iter().enumerate().any(|(at, member)| {
    let left = || member.methods().filter(|method| method.is_left_to_write());
    let writes_others = left().any(|method| found(method.name()).is_some_and(|by| by < at && writes(&mro[by], method.name())));
    member.methods().any(|method| {
      method.is_left_to_write()
        && !(writes_others && !asks(method.name()))
        && found(method.name()) == Some(at)
        && !mro[at + 1..].iter().any(|other| writes(other, method.name()))
    })
  })
}
