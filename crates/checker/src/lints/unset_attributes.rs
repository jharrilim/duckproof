//! `type::unset-attribute`: an attribute a method reads from `self` that no class the object may
//! be of ever sets: not the class, the classes it inherits from, nor any subclass in the project,
//! in their bodies or through `self` in their methods. Code outside the project may still set it
//! (a subclass of its own, or an assignment on an object), so this is not proven.

use std::collections::{BTreeSet, HashSet};

use diagnostics::{Diagnostic, Rule};
use tycheck::{Analysis, Class, Function, Ty};

use super::Findings;

pub(super) fn check(analysis: &Analysis<'_>, findings: &mut Findings) {
  let modules = analysis.modules();
  let probed: HashSet<&str> = modules
    .iter()
    .flat_map(|module| module.names.probed_attributes.iter().map(String::as_str))
    .collect();
  // What classes with a base not known at all set, in their bodies or through `self` in
  // their methods: any of them may be a subclass of any class here.
  let mut set_by_unknown: HashSet<String> = HashSet::new();
  for class in analysis.classes().filter(|class| class.has_unknown_base()) {
    set_by_unknown.extend(class.attributes().map(|(name, _)| name.to_string()));
    set_by_unknown.extend(class.declares().map(str::to_string));
    set_by_unknown.extend(class.methods().flat_map(|method| method.on_self().stores.iter().cloned()));
  }
  let mut seen = HashSet::new();
  for class in analysis.classes().filter(|class| class.methods().next().is_some()) {
    // Every class the object may be of, and every class each of those inherits from.
    let family: BTreeSet<usize> = class
      .subclasses()
      .flat_map(|subclass| subclass.mro().map(|member| member.id))
      .collect();
    let family = || family.iter().map(|member| analysis.class(*member));
    if family().any(|member| completed_elsewhere(member) || gives_unseen(member))
      || class.subclasses().any(lacks_a_method)
    {
      continue;
    }
    let mut set = set_by_unknown.clone();
    for member in family() {
      set.extend(given_by(analysis, member));
    }
    for method in class.methods().filter(|method| method.takes_the_object()) {
      // `getattr(self, name)` reads the name as it is: Python mangles only names written out.
      let written_out = method.on_self().reads.iter().map(|(written, range)| (class.mangled(written), written, range));
      let by_name = method.read_by_name().iter().map(|(name, range)| (name.clone(), name, range));
      for (attr, written, range) in written_out.chain(by_name) {
        if set.contains(&attr)
          || probed.contains(attr.as_str())
          || analysis.sets_on_others(&attr)
          || !seen.insert((method.module(), *range))
        {
          continue;
        }
        let message = format!("`{}` and its subclasses never set `{written}`", class.name());
        findings.report(
          method.module(),
          Diagnostic::new(Rule::UnsetAttribute, message, *range).with_note(
            "reading it raises `AttributeError`, unless code outside the project sets it",
          ),
        );
      }
    }
  }
}

/// Every name `class` gives its objects: in its body, or through `self` in its methods.
fn given_by(analysis: &Analysis<'_>, class: Class<'_>) -> Vec<String> {
  let mut given: Vec<String> = Vec::new();
  for (name, value) in class.attributes() {
    given.push(name.to_string());
    // A function of the module bound in the class body is a method too.
    if let Ty::Function { id, .. } = value {
      given.extend(analysis.function(*id).on_self().stores.iter().cloned());
    }
  }
  given.extend(class.declares().map(str::to_string));
  given.extend(class.slots().map(|slot| class.mangled(slot)));
  for method in class.methods() {
    given.extend(method.on_self().stores.iter().map(|attr| class.mangled(attr)));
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

/// Whether objects of `class` may be given attributes that are not listed.
fn gives_unseen(class: Class<'_>) -> bool {
  class.may_have_more() || class.methods().any(|method| method.on_self().dynamic)
}

/// Whether an object of `class` finds, through its MRO, a method left for a subclass to write:
/// the class is meant to be completed by another. Not one that writes every such method of the
/// classes it inherits from (peewee's `Node.__sql__`): an object of that class is complete as it
/// is. One that replaces a method a class further along writes does not count either: that says
/// the class does not support it (peewee's `Insert.where`), not that it is to be written.
fn lacks_a_method(class: Class<'_>) -> bool {
  let mro: Vec<Class<'_>> = class.mro().collect();
  let defines = |member: &Class<'_>, name: &str| {
    member.holds(name) || member.methods().any(|method| method.name() == name)
  };
  let writes = |member: &Class<'_>, name: &str| {
    defines(member, name)
      && !member
        .methods()
        .any(|method| method.name() == name && left_to_write(method))
  };
  mro.iter().enumerate().any(|(at, member)| {
    member.methods().any(|method| {
      left_to_write(method)
        && mro.iter().position(|other| defines(other, method.name())) == Some(at)
        && !mro[at + 1..].iter().any(|other| writes(other, method.name()))
    })
  })
}

/// Whether `method` raises `NotImplementedError` in its body, outside any block: it is left for a
/// subclass to write, or the class does not support it.
fn left_to_write(method: Function<'_>) -> bool {
  let exprs = method.exprs();
  let named = |expr: hir::ExprId| matches!(&exprs[expr], hir::Expr::Name(name) if name == "NotImplementedError");
  method.definition().body.iter().any(|stmt| {
    let hir::Stmt::Raise {
      value: Some(raised),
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
