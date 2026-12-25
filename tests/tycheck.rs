//! End-to-end checks over `tests/fixtures/*.py`, snapshotting the human-readable diagnostics.

use diagnostics::{
  HumanEmitConfig, SourceMap, emit_concise_string, emit_human_string, json_diagnostics,
};
use checker::{check_project, check_source};
use tycheck::{SourceFile, Ty};

fn fixture(name: &str) -> String {
  let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
  std::fs::read_to_string(path).unwrap()
}

/// A source map holding one fixture under its name.
fn sources_for(name: &str) -> SourceMap {
  SourceMap::from([(name.to_string(), fixture(name))])
}

fn diagnostics_for(name: &str) -> String {
  let sources = sources_for(name);
  let result = check_source(&sources[name]);
  let cfg = HumanEmitConfig {
    colors: false,
    file_label: name.to_string(),
  };
  emit_human_string(&sources, &result.diagnostics, &cfg)
}

/// Diagnostics for a fixture, one per line.
fn concise_for(name: &str) -> String {
  let sources = sources_for(name);
  let result = check_source(&sources[name]);
  emit_concise_string(&sources, name, &result.diagnostics)
}

/// [`concise_for`], with `--why`: each `reveal_type` says why what it shows was given up on.
fn explained_for(name: &str) -> String {
  tycheck::set_explaining(true);
  let explained = concise_for(name);
  tycheck::set_explaining(false);
  explained
}

/// Checks the files of a fixture directory together. Returns each file's diagnostics, one per
/// line, followed by each file's signatures.
fn project(directory: &str, files: &[&str]) -> String {
  let sources: SourceMap = files
    .iter()
    .map(|file| (file.to_string(), fixture(&format!("{directory}/{file}"))))
    .collect();
  let inputs: Vec<SourceFile<'_>> = files
    .iter()
    .map(|file| SourceFile {
      path: file,
      source: &sources[*file],
    })
    .collect();
  let results = check_project(&inputs);

  let mut out = String::new();
  for (file, result) in files.iter().zip(&results) {
    out.push_str(&emit_concise_string(&sources, file, &result.diagnostics));
  }
  out.push('\n');
  for (file, result) in files.iter().zip(&results) {
    for signature in &result.signatures {
      out.push_str(&format!("{file}: {signature}\n"));
    }
  }
  out
}

#[test]
fn concise_format() {
  insta::assert_snapshot!(concise_for("slope.py"));
}

#[test]
fn json_format() {
  let sources = sources_for("slope.py");
  let result = check_source(&sources["slope.py"]);
  let diagnostics = json_diagnostics(&sources, "slope.py", &result.diagnostics);
  insta::assert_snapshot!(serde_json::to_string_pretty(&diagnostics).unwrap());
}

fn signatures_for(name: &str) -> String {
  let result = check_source(&fixture(name));
  let lines: Vec<String> = result.signatures.iter().map(|s| s.to_string()).collect();
  lines.join("\n")
}

#[test]
fn signatures() {
  insta::assert_snapshot!(signatures_for("flow.py"));
}

#[test]
fn signatures_qualify_nested_names_and_show_defaults() {
  let source = "\
def outer(a, b=1, *rest):
    def inner(c):
        return c.d
    return 1
";
  let result = check_source(source);
  let lines: Vec<String> = result.signatures.iter().map(|s| s.to_string()).collect();
  assert_eq!(
    lines,
    [
      "def outer(a, b=..., *rest) -> Literal[1]",
      "def outer.<locals>.inner(c: Protocol[d])"
    ]
  );
}

#[test]
fn slope() {
  insta::assert_snapshot!(diagnostics_for("slope.py"));
}

#[test]
fn values() {
  insta::assert_snapshot!(diagnostics_for("values.py"));
}

#[test]
fn attributes() {
  insta::assert_snapshot!(diagnostics_for("attributes.py"));
}

#[test]
fn flow() {
  insta::assert_snapshot!(diagnostics_for("flow.py"));
}

#[test]
fn rebinding() {
  insta::assert_snapshot!(concise_for("rebinding.py"));
}

#[test]
fn methods() {
  insta::assert_snapshot!(concise_for("methods.py"));
}

#[test]
fn collections() {
  insta::assert_snapshot!(concise_for("collections.py"));
}

#[test]
fn stdlib_objects() {
  insta::assert_snapshot!(concise_for("stdlib_objects.py"));
}

#[test]
fn generators() {
  insta::assert_snapshot!(concise_for("generators.py"));
}

#[test]
fn scoping() {
  insta::assert_snapshot!(concise_for("scoping.py"));
}

#[test]
fn escaping() {
  insta::assert_snapshot!(concise_for("escaping.py"));
}

#[test]
fn mutation() {
  insta::assert_snapshot!(concise_for("mutation.py"));
}

#[test]
fn callables() {
  insta::assert_snapshot!(concise_for("callables.py"));
}

#[test]
fn iterables() {
  insta::assert_snapshot!(concise_for("iterables.py"));
}

#[test]
fn imports() {
  insta::assert_snapshot!(project(
    "shop",
    &[
      "main.py",
      "shop/__init__.py",
      "shop/models.py",
      "shop/pricing.py",
      "shop/reports/__init__.py",
      "shop/reports/summary.py",
    ]
  ));
}

#[test]
fn inheritance() {
  insta::assert_snapshot!(concise_for("inheritance.py"));
}

#[test]
fn hazards() {
  insta::assert_snapshot!(concise_for("hazards.py"));
}

#[test]
fn scripts_do_not_share_state() {
  insta::assert_snapshot!(project(
    "scripts",
    &[
      "first.py",
      "second.py",
      "shared.py",
      "pkg/__init__.py",
      "pkg/shadow.py",
      "third.py",
    ]
  ));
}

/// A program whose import of a module raised (its metaclass did) has not imported it, and
/// another program that imports it once that works makes its classes: nothing of the first
/// program's failure is given up in the second.
#[test]
fn failed_imports_end_their_program_only() {
  insta::assert_snapshot!(project(
    "failed_import_programs",
    &["tool.py", "app.py", "models.py", "registry.py"]
  ));
}

/// The repros from the second and third independent reviews and the cases found in between,
/// each checked on its own. Every answer is what Python gives or `Unknown`, and none of them is an error.
#[test]
fn review_hazards() {
  let names = [
    "abandoned_call_closure_state.py",
    "base_patched_subclass.py",
    "cached_on_the_object.py",
    "fields_contributed_by_name.py",
    "isinstance_tuple_values.py",
    "call_through_union.py",
    "class_patched.py",
    "class_patched_by_unfollowed_code.py",
    "class_reassigned.py",
    "classes_made_by_library_calls.py",
    "constructor_in_unmodelled_statement.py",
    "ctor_not_evaluated.py",
    "dunder_attribute_constraints.py",
    "early_return.py",
    "emptied_list.py",
    "external_base_before_mixin.py",
    "external_base_class_attr.py",
    "for_else_return.py",
    "function_lost_into_unknown.py",
    "global_declared_in_try.py",
    "growth_joins.py",
    "growth_linked_classes.py",
    "growth_object_doubling.py",
    "growth_tuple_concat.py",
    "growth_tuple_doubling.py",
    "implicit_dunders.py",
    "implicit_dunders_missed.py",
    "inplace_set_dict_ops.py",
    "isinstance_tuple_variable.py",
    "lambda_default_alias.py",
    "lazy_body_constraint.py",
    "loop_defines_function.py",
    "loop_makes_classes.py",
    "loop_makes_objects.py",
    "loop_pass_cap.py",
    "lost_alias_collection_relearned.py",
    "metaclass_bool_eq.py",
    "metaclass_call_callback.py",
    "metaclass_through_helper.py",
    "non_function_decorators.py",
    "nonlocal_three_levels.py",
    "param_attr_set_indirectly.py",
    "registry_decorator.py",
    "self_holding_containers.py",
    "set_name_adds_attr.py",
    "stale_copies.py",
    "stale_definition_constraint.py",
    "store_aliases.py",
    "store_calls.py",
    "store_more.py",
    "string_doubling.py",
    "subclass_attr_shadow.py",
    "summary_writes.py",
    "union_callee_fanout.py",
    "unmodelled_operators.py",
    "write_through_lost_alias.py",
  ];
  let out: String = names
    .iter()
    .map(|name| concise_for(&format!("review/{name}")))
    .collect();
  assert!(!out.contains("error["), "{out}");
  insta::assert_snapshot!(out);
}

/// The repros from the fifth independent review, each checked on its own: none of them has an
/// error or a warning.
#[test]
fn fifth_review_hazards() {
  let names = [
    "callee_handler_takes_callers_exception.py",
    "caught_failure_does_not_end_nested_block.py",
    "finally_jump_swallows_exception.py",
    "generator_body_run_at_call.py",
    "name_mangling_class_body.py",
    "pep695_type_parameters.py",
    "property_getter_skipped_by_getattr_hasattr.py",
    "py2_branch_detection_misses_common_tests.py",
    "stub_constructor_ignores_metaclass_call.py",
    "stub_float_return_given_int.py",
    "super_setattr_not_seen.py",
    "unset_attribute_on_common_idioms.py",
    "with_manager_assumed_to_let_through.py",
  ];
  let out: String = names
    .iter()
    .map(|name| concise_for(&format!("review/{name}")))
    .collect();
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// The fifth review's `builtins_added_by_call`: no error and no warning.
#[test]
fn review_builtins_added_by_call() {
  let out = project("review/builtins_added_by_call", &["boot.py", "main.py"]);
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// A name a star import binds that the module binds again: what a function reads under it
/// is not the imported value. No error and no warning.
#[test]
fn review_star_import_shadowed() {
  let out = project("review/star_import_shadowed", &["graph.py", "lib.py"]);
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// The fifth review's `module_attributes_set_by_name`: no error and no warning.
#[test]
fn review_module_attributes_set_by_name() {
  let out = project(
    "review/module_attributes_set_by_name",
    &["colors.py", "main.py", "plugins.py", "registry.py"],
  );
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// The fifth review's `module_first_imported_in_a_call`: no error and no warning.
#[test]
fn review_module_first_imported_in_a_call() {
  let out = project(
    "review/module_first_imported_in_a_call",
    &["counter.py", "db.py", "main.py", "tally.py"],
  );
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// The fifth review's `module_getattr_answer_cached`: no error and no warning.
#[test]
fn review_module_getattr_answer_cached() {
  let out = project(
    "review/module_getattr_answer_cached",
    &["conf.py", "main.py"],
  );
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// The fifth review's `module_run_on_one_branch`: no error and no warning.
#[test]
fn review_module_run_on_one_branch() {
  let out = project(
    "review/module_run_on_one_branch",
    &["main.py", "settings.py"],
  );
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// The fifth review's `namespace_subpackages`: no error and no warning.
#[test]
fn review_namespace_subpackages() {
  let out = project(
    "review/namespace_subpackages",
    &[
      "app/__init__.py",
      "app/handlers/email.py",
      "app/mailer.py",
      "main.py",
    ],
  );
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// The fifth review's `star_import_honours_all`: no error and no warning.
#[test]
fn review_star_import_honours_all() {
  let out = project(
    "review/star_import_honours_all",
    &[
      "lazy.py",
      "main.py",
      "shapes/__init__.py",
      "shapes/circle.py",
      "shapes/square.py",
    ],
  );
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// The fifth review's `suppress_guards`: no error and no warning.
#[test]
fn review_suppress_guards() {
  let out = project(
    "review/suppress_guards",
    &["app/__init__.py", "app/plug.py", "main.py"],
  );
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// The repros from the fourth independent review, each checked on its own: none of them is an
/// error, and none a warning but the one that says a declared `None` is what it rests on.
#[test]
fn fourth_review_hazards() {
  let names = [
    "annotation_name_in_wrong_scope.py",
    "annotation_protocol_and_virtual_subclass.py",
    "annotation_return_warnings_on_fitting_values.py",
    "class_body_locals.py",
    "crash_declared_number_division.py",
    "declared_none_is_not_marked.py",
    "declared_object_decides_a_branch.py",
    "declared_receiver_side_effects.py",
    "dict_views_are_lists.py",
    "documented_limits_now_false_errors.py",
    "function_defaults_assigned.py",
    "implicit_classmethods_taken_for_instance_methods.py",
    "implicit_hooks_not_run.py",
    "lazy_map_filter_reported_at_creation.py",
    "method_taking_only_varargs_not_run.py",
    "reflected_operator_of_subclass.py",
    "self_call_method_shadowed_on_instance.py",
    "self_call_other_class_earlier_in_mro.py",
    "slow_layered_calls.py",
    "stale_requirement_local_function_rebound.py",
    "unpacking_does_not_run_iter.py",
  ];
  let out: String = names
    .iter()
    .map(|name| concise_for(&format!("review/{name}")))
    .collect();
  assert!(!out.contains("error["), "{out}");
  insta::assert_snapshot!(out);
}

/// A call that fails if it is made is reported where it is written, whether or not the line
/// goes on to make it: through `self` as for any other call.
#[test]
fn review_self_call_not_reached() {
  insta::assert_snapshot!(concise_for("review/self_call_not_reached.py"));
}

/// A package's function that imports a subpackage, never called: the subpackage runs at the
/// import that runs it, and keeps what it holds.
#[test]
fn review_package_imports_in_a_definition() {
  let out = project(
    "review/package_imports_in_a_definition",
    &[
      "main.py",
      "top/__init__.py",
      "top/apps/__init__.py",
      "top/apps/registry.py",
    ],
  );
  assert!(
    !out.contains("error[") && !out.contains("warning["),
    "{out}"
  );
  insta::assert_snapshot!(out);
}

/// A class that counts what it makes on itself, in a method that may run at any time, holds a
/// plain number under the name: writing it on an object goes on the object. A class given a
/// value that may be a data descriptor under a name does not.
#[test]
fn review_class_counter() {
  let out = project("review/class_counter", &["fields.py", "main.py"]);
  assert!(!out.contains("error["), "{out}");
  insta::assert_snapshot!(out);
}

/// A name qualified by a module is not taken for a class of the same name in this one.
#[test]
fn review_annotation_qualified_name() {
  let out = project(
    "review/annotation_qualified_name",
    &["main.py", "models.py"],
  );
  assert!(!out.contains("warning["), "{out}");
  insta::assert_snapshot!(out);
}

/// A file another imports is run where it is imported, not before, whatever order they come in.
#[test]
fn review_module_checked_as_if_run_first() {
  let out = project(
    "review/module_checked_as_if_run_first",
    &["handlers.py", "main.py", "settings.py"],
  );
  assert!(!out.contains("error["), "{out}");
  insta::assert_snapshot!(out);
}

/// What one script does to a module they share is not seen by a script that did not import it.
#[test]
fn closures_made_on_import() {
  insta::assert_snapshot!(project(
    "closures_made_on_import",
    &["first.py", "scopes.py", "second.py"]
  ));
}

#[test]
fn test_definitions_kept() {
  insta::assert_snapshot!(project(
    "test_definitions_kept",
    &["a_tests.py", "b_user.py", "things.py"]
  ));
}

#[test]
fn review_cross_file_leak() {
  insta::assert_snapshot!(project(
    "review/leak",
    &["a_writer.py", "b_reader.py", "shared.py"]
  ));
}

/// Two files with one module name: which of them an import means is not known.
#[test]
fn review_duplicate_module_names() {
  insta::assert_snapshot!(project(
    "review/dup_module_names",
    &["a/util.py", "b/main.py", "b/util.py"]
  ));
}

#[test]
fn stdlib_calls() {
  insta::assert_snapshot!(concise_for("stdlib_calls.py"));
}

#[test]
fn stdlib_names() {
  insta::assert_snapshot!(concise_for("stdlib_names.py"));
}

#[test]
fn unset_attributes() {
  insta::assert_snapshot!(concise_for("unset_attributes.py"));
}

#[test]
fn annotated_attributes() {
  insta::assert_snapshot!(concise_for("annotated_attributes.py"));
}

#[test]
fn annotations_of_typing() {
  insta::assert_snapshot!(concise_for("annotations_of_typing.py"));
}

#[test]
fn while_exit() {
  insta::assert_snapshot!(concise_for("while_exit.py"));
}

#[test]
fn type_checking_asserts() {
  insta::assert_snapshot!(concise_for("type_checking_asserts.py"));
}

#[test]
fn exc_info_in_handlers() {
  insta::assert_snapshot!(concise_for("exc_info_in_handlers.py"));
}

#[test]
fn callable_declared() {
  insta::assert_snapshot!(concise_for("callable_declared.py"));
}

#[test]
fn typing_generics_by_name() {
  insta::assert_snapshot!(concise_for("typing_generics_by_name.py"));
}

#[test]
fn methods_of_declared_objects() {
  insta::assert_snapshot!(concise_for("methods_of_declared_objects.py"));
}

#[test]
fn library_methods() {
  insta::assert_snapshot!(concise_for("library_methods.py"));
}

#[test]
fn wrong_calls_under_handlers() {
  insta::assert_snapshot!(concise_for("wrong_calls_under_handlers.py"));
}

#[test]
fn attributes_of_optional() {
  insta::assert_snapshot!(concise_for("attributes_of_optional.py"));
}

#[test]
fn main_blocks_of_imported_modules() {
  let out = project("review/main_blocks_of_imported_modules", &["app.py", "console.py", "rule.py"]);
  insta::assert_snapshot!(out);
}

#[test]
fn method_without_self() {
  insta::assert_snapshot!(concise_for("method_without_self.py"));
}

#[test]
fn annotated_parameters() {
  insta::assert_snapshot!(concise_for("annotated_parameters.py"));
}

#[test]
fn annotation_through_module() {
  insta::assert_snapshot!(project("annotation_through_module", &["main.py", "nodes.py"]));
}

#[test]
fn handed_on_in_call_put_back() {
  insta::assert_snapshot!(concise_for("handed_on_in_call_put_back.py"));
}

#[test]
fn coroutines_kept() {
  insta::assert_snapshot!(concise_for("coroutines_kept.py"));
}

#[test]
fn unawaited_coroutines() {
  insta::assert_snapshot!(concise_for("unawaited_coroutines.py"));
}

#[test]
fn unread_attributes() {
  insta::assert_snapshot!(concise_for("unread_attributes.py"));
}

#[test]
fn forwarded_arguments() {
  insta::assert_snapshot!(concise_for("forwarded_arguments.py"));
}

#[test]
fn findings_inside_try() {
  insta::assert_snapshot!(concise_for("findings_inside_try.py"));
}

#[test]
fn proven_for_one_of_two() {
  insta::assert_snapshot!(concise_for("proven_for_one_of_two.py"));
}

#[test]
fn attributes_set_in_init() {
  insta::assert_snapshot!(concise_for("attributes_set_in_init.py"));
}

#[test]
fn super_init_reaches_object() {
  insta::assert_snapshot!(concise_for("super_init_reaches_object.py"));
}

#[test]
fn class_attributes() {
  insta::assert_snapshot!(concise_for("class_attributes.py"));
}

#[test]
fn may_fail() {
  insta::assert_snapshot!(concise_for("may_fail.py"));
}

/// Reading a function's variable before anything assigns it.
#[test]
fn unbound_names() {
  insta::assert_snapshot!(concise_for("unbound_names.py"));
}

#[test]
fn py2_except() {
  insta::assert_snapshot!(concise_for("py2_except.py"));
}

#[test]
fn module_namespace() {
  insta::assert_snapshot!(concise_for("module_namespace.py"));
}

#[test]
fn py2_dict_methods() {
  insta::assert_snapshot!(concise_for("py2_dict_methods.py"));
}

#[test]
fn names() {
  insta::assert_snapshot!(concise_for("names.py"));
}

/// Imports between the files of a project: a name the module it is imported from does not
/// define is an error.
#[test]
fn names_project() {
  insta::assert_snapshot!(project(
    "names_project",
    &[
      "main.py",
      "pkg/__init__.py",
      "pkg/core.py",
      "pkg/helpers.py",
      "pkg/lazy.py",
      "pkg/versioned.py"
    ]
  ));
}

#[test]
fn generator_functions() {
  insta::assert_snapshot!(concise_for("generator_functions.py"));
}

#[test]
fn descriptors() {
  insta::assert_snapshot!(concise_for("descriptors.py"));
}

#[test]
fn exceptions() {
  insta::assert_snapshot!(concise_for("exceptions.py"));
}

#[test]
fn annotations() {
  insta::assert_snapshot!(concise_for("annotations.py"));
}

#[test]
fn annotations_in_signatures() {
  insta::assert_snapshot!(signatures_for("annotations.py"));
}

#[test]
fn declarations() {
  insta::assert_snapshot!(concise_for("declarations.py"));
}

#[test]
fn failing_calls() {
  insta::assert_snapshot!(concise_for("failing_calls.py"));
}

#[test]
fn self_calls() {
  insta::assert_snapshot!(concise_for("self_calls.py"));
}

#[test]
fn nested_unpacking() {
  insta::assert_snapshot!(concise_for("nested_unpacking.py"));
}

#[test]
fn unpacking_into_attributes() {
  insta::assert_snapshot!(concise_for("unpacking_into_attributes.py"));
}

#[test]
fn self_call_name_assigned_elsewhere() {
  insta::assert_snapshot!(concise_for("self_call_name_assigned_elsewhere.py"));
}

#[test]
fn operators() {
  insta::assert_snapshot!(concise_for("operators.py"));
}

#[test]
fn builtin_collection_operators() {
  insta::assert_snapshot!(concise_for("builtin_collection_operators.py"));
}

#[test]
fn comprehensions() {
  insta::assert_snapshot!(concise_for("comprehensions.py"));
}

#[test]
fn syntax_error() {
  insta::assert_snapshot!(diagnostics_for("syntax_error.py"));
}

#[test]
fn literals_are_value_types() {
  let result = check_source("x = 1\ny = 'a'\nz = None\n");
  assert!(result.diagnostics.is_empty());
  assert_eq!(result.globals["x"], Ty::Int(Some(1)));
  assert_eq!(result.globals["y"], Ty::Str(Some("a".into())));
  assert_eq!(result.globals["z"], Ty::None);
}

#[test]
fn calls_evaluate_with_argument_values() {
  let result = check_source("def add(a, b):\n    return a + b\n\nthree = add(1, 2)\n");
  assert!(result.diagnostics.is_empty());
  assert_eq!(result.globals["three"], Ty::Int(Some(3)));
}

#[test]
fn unsupported_syntax_is_unknown_not_an_error() {
  let result = check_source("import os\nwith os.scandir() as (first, *rest):\n    pass\n");
  assert!(result.diagnostics.is_empty());
  assert_eq!(result.globals["rest"], Ty::External);
}

/// Modules of the standard library the version of Python does not have: the newest version
/// typeshed knows of, and an older one.
#[test]
fn stdlib_versions() {
  insta::assert_snapshot!(concise_for("stdlib_versions.py"));
  let name = "stdlib_versions.py";
  let sources = sources_for(name);
  let file = SourceFile {
    path: name,
    source: &sources[name],
  };
  let result = checker::check_project_for(&[file], (3, 10)).pop().unwrap();
  insta::assert_snapshot!(
    "stdlib_versions_3_10",
    emit_concise_string(&sources, name, &result.diagnostics)
  );
}

/// A file that does not parse (Python 2, here) is not run: its syntax errors are reported, and
/// what it defines is not known to the file importing it.
#[test]
fn syntax_error_project() {
  insta::assert_snapshot!(project("syntax_error_project", &["legacy.py", "main.py"]));
}

/// Python 2 code is parsed as Python 2 when it does not parse as Python 3, and checked: its
/// statements and forms read as the Python 3 code that does the same, and an import in a
/// package that does not say it is relative imports the package's own module first.
#[test]
fn python2_project() {
  insta::assert_snapshot!(project(
    "python2_project",
    &[
      "shapes/__init__.py",
      "shapes/point.py",
      "shapes/draw.py",
      "shapes/store.py",
      "run.py"
    ]
  ));
}

/// Circular imports that fail: an error where the circle fails whichever of its modules is
/// imported first, a warning where it fails when a file nothing imports runs it first.
#[test]
fn circular_project() {
  insta::assert_snapshot!(project(
    "circular_project",
    &[
      "always/__init__.py",
      "always/models.py",
      "always/utils.py",
      "ordered/__init__.py",
      "ordered/base.py",
      "ordered/features.py",
      "regs/__init__.py",
      "regs/handlers.py",
      "regs/registry.py",
      "safe/__init__.py",
      "safe/a.py",
      "safe/b.py",
      "run_ordered.py",
      "run_safe.py",
    ]
  ));
}

/// The single-file repros from the sixth independent review, each checked on its own: none of
/// them has an error.
#[test]
fn sixth_review_hazards() {
  let names = [
    "and_or_narrowing.py",
    "bound_method_changes_container.py",
    "chained_comparison_short_circuits.py",
    "class_body_skips_function_scope.py",
    "finally_sees_handler_exits.py",
    "fstring_format_spec_runs.py",
    "guards_decided.py",
    "isinstance_hooks.py",
    "key_function_not_run_on_empty.py",
    "loop_leaving_early.py",
    "nonlocal_binds_outer_variable.py",
    "noreturn_call_ends_branch.py",
    "while_true_left_by_break.py",
    "python2/genexp_trailing_comma.py",
    "python2/listcomp_leak.py",
    "python2/metaclass_attribute.py",
    "python2/print_soft_keyword.py",
    "python2/print_yield.py",
    "python2/raise_forms.py",
    "python2/true_false_assigned.py",
    "python2/ur_prefix.py",
  ];
  let out: String = names
    .iter()
    .map(|name| concise_for(&format!("review/{name}")))
    .collect();
  assert!(!out.contains("error["), "{out}");
  insta::assert_snapshot!(out);
}

/// The sixth review's projects, each checked on its own: none of them has an error, and only
/// the Python 3 file beside a Python 2 package keeps its two warnings, which are true.
#[test]
fn sixth_review_projects() {
  let projects: [(&str, &[&str]); 12] = [
    (
      "circular_class_body_shadow",
      &["pkg/__init__.py", "pkg/config.py", "pkg/models.py"],
    ),
    ("circular_entry_preimport", &["b.py", "d.py", "main.py"]),
    ("circular_external_star_import", &["a.py", "b.py"]),
    (
      "circular_failure_in_another_cycle",
      &["a.py", "b.py", "c.py", "d.py", "main.py"],
    ),
    ("circular_frame_globals", &["a.py", "b.py"]),
    ("circular_lazy_import", &["handlers.py", "models.py"]),
    ("circular_lazy_type_alias", &["handlers.py", "models.py"]),
    (
      "circular_module_attribute_store",
      &["app.py", "colors.py", "palette.py", "plugins.py"],
    ),
    (
      "function_replaced_from_another_module",
      &["appmod.py", "main.py", "test_appmod.py"],
    ),
    (
      "pep758_except_tuple",
      &[
        "app/__init__.py",
        "app/numbers.py",
        "app/settings.py",
        "app/views.py",
        "handler.py",
        "settings.py",
      ],
    ),
    (
      "python2_package_spread",
      &[
        "lib/__init__.py",
        "lib/_reraise_py2.py",
        "lib/api.py",
        "lib/typing.py",
        "main.py",
        "proj/__init__.py",
        "proj/tools/__init__.py",
        "proj/tools/legacy.py",
        "proj/web/__init__.py",
        "proj/web/forms.py",
      ],
    ),
    (
      "unindexed_submodules",
      &[
        "tests/fixtures/review/unindexed_submodules/pkg/__init__.py",
        "tests/fixtures/review/unindexed_submodules/pkg/core.py",
      ],
    ),
  ];
  let mut out = String::new();
  for (directory, files) in projects {
    // The submodules no file stands for are found on disk, so that project is read from where
    // it is.
    let checked = if directory == "unindexed_submodules" {
      project_on_disk(files)
    } else {
      project(&format!("review/{directory}"), files)
    };
    out.push_str(&format!("## {directory}\n{checked}\n"));
  }
  assert!(!out.contains("error["), "{out}");
  insta::assert_snapshot!(out);
}

/// [`project`] for files given by their path from the repository's root.
fn project_on_disk(files: &[&str]) -> String {
  let sources: SourceMap = files
    .iter()
    .map(|file| (file.to_string(), std::fs::read_to_string(file).unwrap()))
    .collect();
  let inputs: Vec<SourceFile<'_>> = files
    .iter()
    .map(|file| SourceFile {
      path: file,
      source: &sources[*file],
    })
    .collect();
  let results = check_project(&inputs);
  files
    .iter()
    .zip(&results)
    .map(|(file, result)| emit_concise_string(&sources, file, &result.diagnostics))
    .collect()
}

#[test]
fn stdlib_generics() {
  insta::assert_snapshot!(concise_for("stdlib_generics.py"));
}

#[test]
fn swapped_arguments() {
  insta::assert_snapshot!(concise_for("swapped_arguments.py"));
}

#[test]
fn assert_statements() {
  insta::assert_snapshot!(concise_for("assert_statements.py"));
}

#[test]
fn chained_assignment() {
  insta::assert_snapshot!(concise_for("chained_assignment.py"));
}

#[test]
fn loop_else() {
  insta::assert_snapshot!(concise_for("loop_else.py"));
}

#[test]
fn aliases() {
  insta::assert_snapshot!(concise_for("aliases.py"));
}

#[test]
fn self_calls_in_closures() {
  insta::assert_snapshot!(concise_for("self_calls_in_closures.py"));
}

#[test]
fn late_calls() {
  insta::assert_snapshot!(concise_for("late_calls.py"));
}

#[test]
fn late_call_arguments() {
  insta::assert_snapshot!(concise_for("late_call_arguments.py"));
}

#[test]
fn super_with_star_arguments() {
  insta::assert_snapshot!(concise_for("super_with_star_arguments.py"));
}

#[test]
fn metaclass_self_calls() {
  insta::assert_snapshot!(concise_for("metaclass_self_calls.py"));
}

#[test]
fn membership() {
  insta::assert_snapshot!(concise_for("membership.py"));
}

#[test]
fn exec_namespaces() {
  insta::assert_snapshot!(concise_for("exec_namespaces.py"));
}

#[test]
fn names_from_outside() {
  insta::assert_snapshot!(concise_for("names_from_outside.py"));
}

#[test]
fn names_only_looked_up() {
  insta::assert_snapshot!(project("names_only_looked_up", &["main.py", "adds.py"]));
}

#[test]
fn undefined_names_beside_exec() {
  insta::assert_snapshot!(concise_for("undefined_names_beside_exec.py"));
}

#[test]
fn undefined_names_beside_sys_modules() {
  insta::assert_snapshot!(concise_for("undefined_names_beside_sys_modules.py"));
}

#[test]
fn imports_beside_sys_modules() {
  insta::assert_snapshot!(project(
    "sys_modules_imports",
    &["main.py", "colors.py", "registry.py"]
  ));
}

#[test]
fn imports_beside_import_hooks() {
  insta::assert_snapshot!(project(
    "import_hook_submodules",
    &["main.py", "ext/__init__.py"]
  ));
}

#[test]
fn self_calls_class_handed_on() {
  insta::assert_snapshot!(concise_for("self_calls_class_handed_on.py"));
}

#[test]
fn unittest_runs() {
  insta::assert_snapshot!(concise_for("unittest_runs.py"));
}

#[test]
fn copied_objects() {
  insta::assert_snapshot!(concise_for("copied_objects.py"));
}

#[test]
fn attribute_hooks_followed() {
  insta::assert_snapshot!(concise_for("attribute_hooks_followed.py"));
}

#[test]
fn objects_through_builtins() {
  insta::assert_snapshot!(concise_for("objects_through_builtins.py"));
}

#[test]
fn closures_kept_apart() {
  insta::assert_snapshot!(concise_for("closures_kept_apart.py"));
}

#[test]
fn unpacked_arguments() {
  insta::assert_snapshot!(concise_for("unpacked_arguments.py"));
}

#[test]
fn rendering_followed() {
  insta::assert_snapshot!(concise_for("rendering_followed.py"));
}

#[test]
fn getattr_with_default() {
  insta::assert_snapshot!(concise_for("getattr_with_default.py"));
}

#[test]
fn class_value_tests() {
  insta::assert_snapshot!(concise_for("class_value_tests.py"));
}

#[test]
fn stub_variables() {
  insta::assert_snapshot!(concise_for("stub_variables.py"));
}

#[test]
fn plain_class_values() {
  insta::assert_snapshot!(concise_for("plain_class_values.py"));
}

#[test]
fn class_state() {
  insta::assert_snapshot!(concise_for("class_state.py"));
}

#[test]
fn metaclass_made() {
  insta::assert_snapshot!(concise_for("metaclass_made.py"));
}

#[test]
fn dict_entries() {
  insta::assert_snapshot!(concise_for("dict_entries.py"));
}

#[test]
fn exact_values() {
  insta::assert_snapshot!(concise_for("exact_values.py"));
}

#[test]
fn picked_by_name() {
  insta::assert_snapshot!(concise_for("picked_by_name.py"));
}

#[test]
fn conversions() {
  insta::assert_snapshot!(concise_for("conversions.py"));
}

#[test]
fn alternatives() {
  insta::assert_snapshot!(concise_for("alternatives.py"));
}

#[test]
fn maybe_objects() {
  insta::assert_snapshot!(concise_for("maybe_objects.py"));
}

#[test]
fn call_summaries() {
  insta::assert_snapshot!(concise_for("call_summaries.py"));
}

#[test]
fn exec_in_module() {
  insta::assert_snapshot!(concise_for("exec_in_module.py"));
}

#[test]
fn released_names() {
  insta::assert_snapshot!(project("released_names", &["registry.py", "app.py"]));
}

#[test]
fn library_unittest() {
  insta::assert_snapshot!(concise_for("library_unittest.py"));
}

#[test]
fn library_reduce() {
  insta::assert_snapshot!(concise_for("library_reduce.py"));
}

#[test]
fn descriptor_shadowed() {
  insta::assert_snapshot!(concise_for("descriptor_shadowed.py"));
}

#[test]
fn hashing_reaches() {
  insta::assert_snapshot!(concise_for("hashing_reaches.py"));
}

#[test]
fn summary_cached_closures() {
  insta::assert_snapshot!(concise_for("summary_cached_closures.py"));
}

#[test]
fn known_counts() {
  insta::assert_snapshot!(concise_for("known_counts.py"));
}

#[test]
fn read_hooks_cut() {
  insta::assert_snapshot!(concise_for("read_hooks_cut.py"));
}

#[test]
fn escaped_keeps_class() {
  insta::assert_snapshot!(concise_for("escaped_keeps_class.py"));
}

#[test]
fn escaped_class_reassigned() {
  insta::assert_snapshot!(concise_for("escaped_class_reassigned.py"));
}

#[test]
fn related_field_kept() {
  insta::assert_snapshot!(concise_for("related_field_kept.py"));
}

#[test]
fn any_all_generators() {
  insta::assert_snapshot!(concise_for("any_all_generators.py"));
}

#[test]
fn models_kept_known() {
  insta::assert_snapshot!(concise_for("models_kept_known.py"));
}

#[test]
fn builtin_isinstance_narrowing() {
  insta::assert_snapshot!(concise_for("builtin_isinstance_narrowing.py"));
}

#[test]
fn strings_kept_apart() {
  insta::assert_snapshot!(concise_for("strings_kept_apart.py"));
}

#[test]
fn more_operators() {
  insta::assert_snapshot!(concise_for("more_operators.py"));
}

#[test]
fn slices() {
  insta::assert_snapshot!(concise_for("slices.py"));
}

#[test]
fn narrowing_attributes_and_literals() {
  insta::assert_snapshot!(concise_for("narrowing_attributes_and_literals.py"));
}

#[test]
fn unpacking() {
  insta::assert_snapshot!(concise_for("unpacking.py"));
}

#[test]
fn del_statements() {
  insta::assert_snapshot!(concise_for("del_statements.py"));
}

#[test]
fn dataclasses_made() {
  insta::assert_snapshot!(concise_for("dataclasses_made.py"));
}

#[test]
fn star_all_project() {
  insta::assert_snapshot!(project(
    "star_all_project",
    &["main.py", "grown_main.py", "pkg/__init__.py", "pkg/sub.py", "pkg/grown.py"]
  ));
}

#[test]
fn class_needed() {
  insta::assert_snapshot!(concise_for("class_needed.py"));
}

#[test]
fn match_statement() {
  insta::assert_snapshot!(concise_for("match_statement.py"));
}

#[test]
fn chained_comparisons() {
  insta::assert_snapshot!(concise_for("chained_comparisons.py"));
}

#[test]
fn type_is_narrowing() {
  insta::assert_snapshot!(concise_for("type_is_narrowing.py"));
}

#[test]
fn fstrings_folded() {
  insta::assert_snapshot!(concise_for("fstrings_folded.py"));
}

#[test]
fn async_await() {
  insta::assert_snapshot!(concise_for("async_await.py"));
}

#[test]
fn maybe_set_attributes() {
  insta::assert_snapshot!(concise_for("maybe_set_attributes.py"));
}

#[test]
fn attributes_by_worked_out_name() {
  insta::assert_snapshot!(concise_for("attributes_by_worked_out_name.py"));
}

#[test]
fn try_handler_states() {
  insta::assert_snapshot!(concise_for("try_handler_states.py"));
}

#[test]
fn extend_with_nothing() {
  insta::assert_snapshot!(concise_for("extend_with_nothing.py"));
}

#[test]
fn sentinels_and_abcs() {
  insta::assert_snapshot!(concise_for("sentinels_and_abcs.py"));
}

#[test]
fn dict_object_keys() {
  insta::assert_snapshot!(concise_for("dict_object_keys.py"));
}

#[test]
fn dict_subclasses() {
  insta::assert_snapshot!(concise_for("dict_subclasses.py"));
}

#[test]
fn why_unknown() {
  insta::assert_snapshot!(explained_for("why_unknown.py"));
}

#[test]
fn why_value_origins() {
  insta::assert_snapshot!(explained_for("why_value_origins.py"));
}

#[test]
fn why_module_variables() {
  insta::assert_snapshot!(explained_for("why_module_variables.py"));
}

#[test]
fn module_globals() {
  insta::assert_snapshot!(project("module_globals", &["main.py", "pkg/__init__.py", "pkg/a.py", "pkg/b.py"]));
}

#[test]
fn why_declared_attributes() {
  insta::assert_snapshot!(explained_for("why_declared_attributes.py"));
}

#[test]
fn assigned_elsewhere() {
  insta::assert_snapshot!(concise_for("assigned_elsewhere.py"));
}

#[test]
fn why_across_modules() {
  tycheck::set_explaining(true);
  let out = project("why_across_modules", &["store.py", "main.py"]);
  tycheck::set_explaining(false);
  insta::assert_snapshot!(out);
}

#[test]
fn declared_objects_handed_on() {
  insta::assert_snapshot!(concise_for("declared_objects_handed_on.py"));
}

#[test]
fn objects_handed_on() {
  insta::assert_snapshot!(project("objects_handed_on", &["main.py", "sentinel.py"]));
}

#[test]
fn classes_kept() {
  insta::assert_snapshot!(project("classes_kept", &["main.py", "outcomes.py", "plugin.py"]));
}

#[test]
fn type_aliases() {
  insta::assert_snapshot!(project("type_aliases", &["kinds.py", "main.py"]));
}

#[test]
fn setattr_name_or_none() {
  insta::assert_snapshot!(concise_for("setattr_name_or_none.py"));
}

#[test]
fn remembered_defaultdict() {
  insta::assert_snapshot!(concise_for("remembered_defaultdict.py"));
}

#[test]
fn remembered_calls() {
  insta::assert_snapshot!(concise_for("remembered_calls.py"));
}

#[test]
fn false_missing_keys() {
  insta::assert_snapshot!(concise_for("false_missing_keys.py"));
}

#[test]
fn plugin_registry() {
  insta::assert_snapshot!(project("plugin_registry", &["registry.py", "plugin.py", "main.py"]));
}

#[test]
fn stub_base_imported() {
  insta::assert_snapshot!(concise_for("stub_base_imported.py"));
}

#[test]
fn attributes_made() {
  insta::assert_snapshot!(concise_for("attributes_made.py"));
}

#[test]
fn generic_bases() {
  insta::assert_snapshot!(concise_for("generic_bases.py"));
}

#[test]
fn builtin_calls() {
  insta::assert_snapshot!(concise_for("builtin_calls.py"));
}

#[test]
fn attributes_assigned() {
  insta::assert_snapshot!(concise_for("attributes_assigned.py"));
}

#[test]
fn constructor_given_up() {
  insta::assert_snapshot!(concise_for("constructor_given_up.py"));
}

#[test]
fn perhaps_replaced() {
  insta::assert_snapshot!(concise_for("perhaps_replaced.py"));
}

#[test]
fn super_calls() {
  insta::assert_snapshot!(concise_for("super_calls.py"));
}

#[test]
fn decorated_methods() {
  insta::assert_snapshot!(concise_for("decorated_methods.py"));
}

#[test]
fn declared_returns() {
  insta::assert_snapshot!(concise_for("declared_returns.py"));
}

/// Modules that import each other only for their annotations, under `if TYPE_CHECKING:`.
#[test]
fn type_checking_project() {
  insta::assert_snapshot!(project(
    "type_checking_project",
    &[
      "main.py",
      "pkg/__init__.py",
      "pkg/app.py",
      "pkg/buffer.py",
      "pkg/doc.py",
      "pkg/keys.py",
      "pkg/shared.py",
    ]
  ));
}

/// Tests of values declared to be one of several things, descriptors declared by what they give, and
/// functions with overloads.
#[test]
fn tests_of_declared() {
  insta::assert_snapshot!(concise_for("tests_of_declared.py"));
}

/// Files, as `typing` and `io` declare them and as `open` gives them.
#[test]
fn files() {
  insta::assert_snapshot!(concise_for("files.py"));
}

#[test]
fn files_replaced() {
  insta::assert_snapshot!(concise_for("files_replaced.py"));
}

/// What methods store on their object from annotated parameters, as other methods find it.
#[test]
fn attributes_from_parameters() {
  insta::assert_snapshot!(concise_for("attributes_from_parameters.py"));
}

#[test]
fn written_beside_unpacked() {
  insta::assert_snapshot!(concise_for("written_beside_unpacked.py"));
}

#[test]
fn declared_callables() {
  insta::assert_snapshot!(concise_for("declared_callables.py"));
}

#[test]
fn tests_against_annotations() {
  insta::assert_snapshot!(concise_for("tests_against_annotations.py"));
}

#[test]
fn near_working_code() {
  insta::assert_snapshot!(concise_for("near_working_code.py"));
}

#[test]
fn own_raises_caught() {
  insta::assert_snapshot!(concise_for("own_raises_caught.py"));
}

#[test]
fn iterators_gone_through_twice() {
  insta::assert_snapshot!(concise_for("iterators_gone_through_twice.py"));
}

#[test]
fn py2_iterators() {
  insta::assert_snapshot!(concise_for("py2_iterators.py"));
}

#[test]
fn changed_during_iteration() {
  insta::assert_snapshot!(concise_for("changed_during_iteration.py"));
}

#[test]
fn abc_bases() {
  insta::assert_snapshot!(concise_for("abc_bases.py"));
}

#[test]
fn module_tables_only_read() {
  insta::assert_snapshot!(concise_for("module_tables_only_read.py"));
}

#[test]
fn tests_held_in_names() {
  insta::assert_snapshot!(concise_for("tests_held_in_names.py"));
}

#[test]
fn module_constants_bound_once() {
  insta::assert_snapshot!(concise_for("module_constants_bound_once.py"));
}

#[test]
fn operators_on_none() {
  insta::assert_snapshot!(concise_for("operators_on_none.py"));
}

#[test]
fn iterator_passes_that_stop() {
  insta::assert_snapshot!(concise_for("iterator_passes_that_stop.py"));
}

#[test]
fn changed_during_iteration_parameters() {
  insta::assert_snapshot!(concise_for("changed_during_iteration_parameters.py"));
}

#[test]
fn changed_during_iteration_attributes() {
  insta::assert_snapshot!(concise_for("changed_during_iteration_attributes.py"));
}

#[test]
fn taking_what_is_not_there() {
  insta::assert_snapshot!(concise_for("taking_what_is_not_there.py"));
}

#[test]
fn arguments_refused() {
  insta::assert_snapshot!(concise_for("arguments_refused.py"));
}

#[test]
fn lists_in_lists() {
  insta::assert_snapshot!(concise_for("lists_in_lists.py"));
}

#[test]
fn frozen_sets() {
  insta::assert_snapshot!(concise_for("frozen_sets.py"));
}

#[test]
fn bound_again_before() {
  insta::assert_snapshot!(concise_for("bound_again_before.py"));
}

#[test]
fn unpacking_counts() {
  insta::assert_snapshot!(concise_for("unpacking_counts.py"));
}

#[test]
fn length_and_subscription() {
  insta::assert_snapshot!(concise_for("length_and_subscription.py"));
}

#[test]
fn list_index_past_end() {
  insta::assert_snapshot!(concise_for("list_index_past_end.py"));
}

#[test]
fn python2_program() {
  insta::assert_snapshot!(project("python2_program", &["legacy.py", "status.py"]));
}

#[test]
fn tables_bound_after_readers() {
  insta::assert_snapshot!(concise_for("tables_bound_after_readers.py"));
}

#[test]
fn isinstance_results_carried() {
  insta::assert_snapshot!(concise_for("isinstance_results_carried.py"));
}

#[test]
fn sys_modules_lookups() {
  insta::assert_snapshot!(concise_for("sys_modules_lookups.py"));
}

#[test]
fn sys_modules_written() {
  insta::assert_snapshot!(concise_for("sys_modules_written.py"));
}

#[test]
fn setattr_on_a_local() {
  insta::assert_snapshot!(concise_for("setattr_on_a_local.py"));
}

#[test]
fn setattr_on_a_module_name() {
  insta::assert_snapshot!(concise_for("setattr_on_a_module_name.py"));
}

#[test]
fn tables_made_by_calls() {
  insta::assert_snapshot!(concise_for("tables_made_by_calls.py"));
}

#[test]
fn refused_and_unset() {
  insta::assert_snapshot!(concise_for("refused_and_unset.py"));
}

#[test]
fn names_bound_further_on() {
  insta::assert_snapshot!(concise_for("names_bound_further_on.py"));
}
