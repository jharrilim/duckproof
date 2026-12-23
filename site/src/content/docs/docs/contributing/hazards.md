---
title: "Known hazards"
description: "Cases where the checker gave a confidently wrong answer or did not finish, and what it does now."
---

A hazard is a case where the checker gives a confidently wrong type, which can select the wrong
branch or produce a false error, or where it does not finish. Hazards come before new coverage.
When one is found, add it here with a repro.

Every fixture is also run in real Python by `tests/ground_truth.rs`, which fails if a revealed
type does not admit the value Python has there, or an error is reported on a statement that
runs without raising. Of what the checker says across the 218 single-file fixtures, Python gets
to see 977 of 1,089 revealed types and 164 of 216 errors; the rest are on paths a run does not
take. It does not cover the fixtures made of several files, and it only sees the paths the
fixtures exercise: it keeps what has been found from coming back, and does not replace a review.

Six independent reviews have written adversarial programs and compared the checker's answers
with what Python does. The first found twenty hazards, the second sixteen, the third twenty, the
fourth twenty-one, the fifth twenty-one and the sixth thirty-three. Those are fixed (one of the
fourth's is kept, by rule: row 5 of its table), with the first review's cases in
`tests/fixtures/hazards.py` and `tests/fixtures/scripts/` and the repros of the others kept
whole in `tests/fixtures/review/`.

## Found while measuring

| # | Hazard | Repro | Now |
| - | ------ | ----- | --- |
| 1 | A name a star import binds and the module binds again was taken, in a function defined before that, to be the imported value: peewee's `examples/graph.py` does `from peewee import *` and then defines its own `Node`, whose methods call `Node.select()`, which peewee's `Node` lacks | `star_import_shadowed/` | It is rebound: what a function reads under it is not known where the function is defined. |
| 2 | A call in the arguments of another (`lookup(zip(keys, values))`) lost count of the conditions around the statement, so a name read there under a later `if`, which made sure it was assigned, was warned of as maybe unbound: Ansible's `cmd.append(','.join(group_diff))` and three more, and peewee's `pks` once its loop's `else` was modelled | `unbound_names.py` | The conditions around the outer call are counted while a call in its arguments is evaluated. |
| 3 | Past a loop that did not go round, inside another loop, a name was warned of as unassigned the first time through the outer loop, when each iteration of the inner loop that left it unassigned did so for a reason of its own (a `try` left by an exception): peewee's `model_attr` | `unbound_names.py` | Where the iterations' reasons differ from the way in, not going round is one of the reasons for the way in. A loop keeps its number each time it is inferred, so the loop around it still settles. |
| 4 | A `for` over a tuple known not to be empty was taken to maybe not go round: rich's `pick_bool(False)`, whose loop returns from its first iteration, was warned of as reading its loop variable unassigned after the loop | `unbound_names.py` | It goes round at least once: past it are only the ends of iterations, and if no iteration ends, nothing gets past it. |
| 5 | A loop that defined a function, or called one that did, never settled: each pass made a new function, and the call a new frame for it to close over. Out of passes, the loop forgot everything the program held, other modules' variables included. peewee's `_resolve_model_columns` builds converters with `safe_python_value(...)` in a loop, after which `multi_types` was `Unknown` everywhere | `loop_defines_function.py` | Each pass gives the same runs the same numbers and the same definitions the same functions, as it gives the same loops the same numbers, so the passes end alike. A run whose functions nothing can reach any more is not kept. |
| 6 | `isinstance(value, multi_types)`, with `multi_types` a tuple of builtin classes the module binds once, was not decided, so following `Value(1)` warned that iterating over `1` may fail; it also left `range`, `slice` and `memoryview` out of the builtin classes it knows, and did not decide a class of `types` | `isinstance_tuple_variable.py` | Decided as for the tuple written out. A class of `types` (`GeneratorType`) is not the type of a builtin value, except `NoneType` for `None`. |
| 7 | A loop that made an object each time round, and on another path wrote to what the variable holding it held, never settled. A join folded each pass's object into one that stands for them all; the next pass wrote through that one, and so to the object made the pass before, which held less. Every pass left the object it made last changed. Out of passes, the loop forgot everything the program held. django's `regex_helper.normalize` (`result = result[:start] + [inner]` on one path, `result.append(ch)` on others) did so on every call. So did a loop that joined two objects it made into a new one standing for both, given up on in the next pass (django's `FilterExpression.resolve`), and one that called a function whose own loop made an object on its way out by `return` (django's `autoreload.code_changed`), which that loop does not name. Of the runs of loops that never settled on the yardsticks, these were all 43 in django, 20 of 62 in Ansible, 6 of 8 in peewee and 1 of 1 in rich | `loop_makes_objects.py` | An object made in a silent pass is named after where it was made, as a run is: the expression, and how many objects that expression made before in the pass. The first made there stands for several from the join of its pass on; an object made there in a later pass takes its name where that pass is joined (the object under its own name holds what the named one does, and is folded into it). An object a join makes to stand for others is named after where the join is, as one an expression makes is; one a pass made that left the loop by `return`, `break` or an exception is named by the loop around it. No pass makes one more object than the last, so the passes end alike. |
| 8 | A loop that called a function that defines a class never settled: each pass's call made a new class, and the frame its methods close over held one more class each time. Out of passes, the loop forgot everything the program held. Ansible's `safe_eval` defines `CleansingNodeVisitor`, and `template` reaches it from loops over a play's handlers; of the runs of loops that never settled on the yardsticks, this was 42 of 62 in Ansible and 2 of 8 in peewee | `loop_makes_classes.py` | A class statement run again in the same run (an activation a pass gives the same number each time round) makes the same class, as a definition makes the same function; what happened to the class since (patches, replaced, given attributes by name) still happened to it. |

## Found by the sixth review

One row per underlying cause, most serious first. The repro is the file or directory of that
name in `tests/fixtures/review/`. The sixth review looked at what was added since the fifth:
the `may-fail` warning and the call-site errors it sits beside, operands that are not
modelled, locals read before they are assigned, imports of modules the target Python does not
have, imports that fail because modules import each other, and Python 2. Four reviewers tried
about 700 cases: about 120 programs for unbound locals, 300 for calls that may fail, 75 for
imports and 190 for Python 2. Rows 1 to 29 were false errors (or, for Python 2, false syntax
errors and wrong types); rows 30 to 33 were warnings whose stated reason was false.

| # | Hazard | Repro | What the checker does now |
| - | ------ | ----- | ------------------------- |
| 1 | A call that never returns did not end its branch, so a variable the other branch assigned was reported read before assignment at every call: `sys.exit`, `exit()`, `parser.error`, a helper that always raises, `assert False` | `noreturn_call_ends_branch.py` | The path ends there: at a call of a function of the project that always raises, of `exit` or `quit`, or of one whose stub returns `NoReturn` or `Never`, and at `assert False` or `assert 0`. Where a branch a test decides ends in a call that is not followed (`parser.error(...)`), what a call finds unassigned after it is not reported. |
| 2 | In Python 2, `print type(x)`, `print match.group(0)` and `exec type in ns` were syntax errors: a soft keyword after `print` was not taken to start an expression | `python2/print_soft_keyword.py` | They are print and exec statements. |
| 3 | One Python 2 file made every file under its top-level package Python 2: `import typing` became the package's own `typing.py`, and the standard library checks of the Python 3 files were dropped | `python2_package_spread/` | Python 2 spreads only to the other modules of the package directory the file is in. In a file that parses as Python 3 too, `import json` beside a `json.py` is still the standard library's. |
| 4 | Python 3.14's `except ValueError, TypeError:` (PEP 758) was read as Python 2's `except ValueError as TypeError:`, binding `TypeError` and making the file and its package Python 2 | `pep758_except_tuple/` | Only a handler whose second name is written as a variable is (`e`, `self.error`, `(a, b)`) makes the file Python 2; a capitalized name is a type. |
| 5 | A `finally` did not see what a handler or an `else` bound before leaving by `return` or `raise` | `finally_sees_handler_exits.py` | The `finally` is checked from every way into it: the `try` ending, and each handler or `else` that leaves early. What comes after it is checked from the paths that go on. |
| 6 | A Python 2 list comprehension's variable was taken to be its own, as in Python 3 | `python2/listcomp_leak.py` | In a Python 2 file it is bound in the function, class or module around it. |
| 7 | A loop that may stop early (`return` or `break` in it), and `any` and `all`, were taken to need something of every element | `loop_leaving_early.py` | Only the elements before it stops need it, and which those are is not known: nothing is required of every element. |
| 8 | A function replaced from another module (`appmod.load = ...`, `mock.patch("appmod.load")`, `mock.patch.object(appmod, "load")`, `@mock.patch("__main__.f")`) was still followed, and what it required still held | `function_replaced_from_another_module/` | A function so replaced is not followed, and what a function that calls it requires no longer holds. A name `mock.patch` or `mock.patch.object` replaces holds `Unknown` from there on, so a function of the module that calls it through the name does not reach the original. |
| 9 | `isinstance` was decided for an object whose class sets `__class__` (lazy proxies), and against a class whose metaclass defines `__instancecheck__` | `isinstance_hooks.py` | Neither is decided; nor is `isinstance` against a class with unknown bases or a metaclass. |
| 10 | Python 2's `raise E, V` was always `E(V)`, though `V` may be `None` (`E()`), a tuple (`E(*V)`) or an `E` already (raised as it is) | `python2/raise_forms.py` | `E(V)` when `V` is written out as a value; otherwise what is raised is left to what `V` turns out to be. |
| 11 | Python 2's `__metaclass__ = M` in a class body was ignored | `python2/metaclass_attribute.py` | The class has a metaclass, so what it has is not known. |
| 12 | `sorted`, `list.sort`, `min` and `max` called `key` even with no elements, and as if on every path | `key_function_not_run_on_empty.py` | `key` is not called for a collection known to be empty, and otherwise is called as on some paths only. A loop over `""` does not run. |
| 13 | A variable assigned only by a nested function's `nonlocal` was reported read before assignment | `nonlocal_binds_outer_variable.py` | `nonlocal` binds the variable of the nearest function around that has it. |
| 14 | A list or dict changed through a bound method taken as a value (`add = items.append`, `getattr(items, "append")`, `table.__setitem__`) was still known to be empty, so a loop over it did not run | `bound_method_changes_container.py` | Taking an attribute of a list, set or dict as a value (other than `__class__`), or with `getattr`, forgets what it holds. |
| 15 | A class body in a function looked up a name the class also assigns in the function | `class_body_skips_function_scope.py` | It looks in the class, then the module and the builtins, as Python does. |
| 16 | When replaying imports, a class body's reads of its own names (a property's `@config.setter`) were taken as reads of the module's | `circular_class_body_shadow/` | A read in a class body of a name the class body binds is not a read of the module. |
| 17 | `app.registry = {}` from another module, and `sys.modules["app"].X = 1`, did not count as binding the name | `circular_module_attribute_store/` | The first binds it; the second, in `app.py`, means the module may bind names unseen, as `sys.modules[__name__]` does. |
| 18 | A submodule the checker does not index (a C extension, a directory with no Python files) was taken as missing | `unindexed_submodules/` | A directory or `.so`, `.pyd` or `.pyc` file of that name beside the package's `__init__.py` is a submodule. |
| 19 | `from os.path import *` bound a name `*` | `circular_external_star_import/` | A star import from outside the project may bind anything. |
| 20 | A failure in one circle of imports made another circle's warning an error | `circular_failure_in_another_cycle/` | Only failures inside the circle being judged count. |
| 21 | PEP 810's `lazy import` was replayed as an eager import | `circular_lazy_import/` | It binds the name and runs nothing. |
| 22 | A `type` alias's value and a type parameter's bound were taken as read at import, though Python evaluates them only when asked | `circular_lazy_type_alias/` | They are not read. |
| 23 | Names written through `sys._getframe().f_globals` were not seen | `circular_frame_globals/` | `f_globals` means the module may bind names unseen. |
| 24 | Chained comparisons evaluated every operand, so the effects of one Python never reaches were kept (`5 < 0 < clear()`) | `chained_comparison_short_circuits.py` | `a < b < c` is evaluated as `a < b and b < c`, with `b` once. |
| 25 | Expressions in an f-string's format spec (`{x:>{c.width()}}`) were dropped, with their effects | `fstring_format_spec_runs.py` | They are evaluated. |
| 26 | Python 2's `True, False = 1, 0` was a syntax error | `python2/true_false_assigned.py` | `True` and `False` are names in Python 2. |
| 27 | Python 2's `print (yield)` was a syntax error | `python2/print_yield.py` | It is a print statement. |
| 28 | Python 2's `ur"abc"` kept its opening quote in the value | `python2/ur_prefix.py` | `Literal["abc"]`. |
| 29 | In Python 2, `list(x for x in nums,)` iterated `(nums,)`: `[x for x in 1, 2]` was taken for every kind of comprehension, and the trailing comma was then rejected | `python2/genexp_trailing_comma.py` | An unparenthesized tuple is taken only in a list comprehension, and a trailing comma after a call's only generator is allowed in Python 2. |
| 30 | No narrowing came from the right operand of `and` or `or` when the left was not decided (`if verbose and x is not None:`) | `and_or_narrowing.py` | It narrows the branch it decides, in `if`, `while` and conditional expressions. |
| 31 | Guards whose answer is certain were not decided: `hasattr(None, "name")`, `isinstance(x, object)`, `isinstance(A, type)` | `guards_decided.py` | All decided. |
| 32 | `while True:` was taken to end when its test is false | `while_true_left_by_break.py` | A loop whose test is written as true is left only by `break`. |
| 33 | The warning for a file that runs a circle first did not see a module of the circle imported before it in a `try` or by a called function | `circular_entry_preimport/` | No warning when a module the file runs imports a member of the circle on a path the replay does not follow. |

Also fixed: the message for a module that never binds a name said it "binds `X` only further on";
it now says it "has not been given `X`".

Not fixed:

- `name::undefined` in the dead arm of `x if False else y`. `if False:` blocks are checked as
  pyflakes checks them, and never run.
- Warnings that are true of the stubs but noise on legacy code: `1` passed for a `bool`
  (`os.makedirs(..., exist_ok=1)`), `textwrap.fill(width=5.0)`, and a standard library function
  replaced in the same file still checked against its stub.
- A Python 3 file whose only problem is a `TabError` parses as Python 2 and is kept as that, so
  the `TabError` is not reported; so is a Python 3 file with a few stray `print "x"` lines, where
  the syntax error is then reported on a valid `nonlocal`.
- `from typing import io` on Python 3.10 is warned about though 3.10 has it (removed in 3.13).

What these cost:

- Row 7 takes requirements away: a function such as `first(items)`, which returns the first
  element with a name, no longer requires `Iterable[Protocol[name]]`, so `first([None])` is not
  an error. In `iterables.py`, `items: Iterable[Protocol[name]]` became `Iterable[Unknown]`.
- Row 9 makes `isinstance` against a class whose bases are not known, or that has a metaclass,
  undecided, and such guards now give warnings where they gave errors.
- Row 1's second half: an unassigned read after a decided branch that ends in a call not
  followed is not reported at the call. It is still reported at the definition, as a warning.
- In the yardsticks, ansible gained four warnings that are true (`base64.encodestring`, removed
  in 3.9, and `pipes`, removed in 3.13), in files that row 3 no longer takes to be Python 2.
  Nothing else moved.
- Mutation numbers did not move: of the mistakes `mutate.py` makes without running tests, 89
  of 263 in toolz and 67 of 294 in peewee are caught by an error, before these fixes and after.

## Found by the fifth review

One row per underlying cause, most serious first. The repro is the file or directory of that
name in `tests/fixtures/review/`. The fifth review looked at what was added since the fourth:
`try` and `with`, the three decorators, generators, names and attributes, unset attributes and
the standard library's stubs. It tried about 250 cases.

| # | Hazard | Repro | What the checker does now |
| - | ------ | ----- | ------------------------- |
| 1 | Private names (`self.__helper`, `cls.__count`): reads were mangled, the class body's own definitions were not | `name_mangling_class_body.py` | A name bound or read in a class body itself is mangled as Python does, `_Class__x`; so is what the unset-attribute check compares. |
| 2 | What a generator gives was worked out from the state where it is made, though its body runs when it is gone through | `generator_body_run_at_call.py` | Worked out as for a definition: what exists now holds nothing known. A generator expression gives `Iterable[Unknown]`. Either is precise when handed straight to `list`, `tuple`, `set`, `dict`, `sum`, `any`, `all`, `sorted`, `min` or `max`, which go through it at once. |
| 3 | A module first run on one branch was taken to have run on every path | `module_run_on_one_branch/` | At a join, a module that has run on one path only holds nothing known. |
| 4 | A module first imported inside a function or a loop was later run from scratch | `module_first_imported_in_a_call/` | A module first imported in a call being followed, or a class body, runs there, as Python runs it. Where it cannot be run (a loop's silent passes) it may have run, and been changed, unseen: once run, what it holds is not known. So with a call from module level that is put back when its limit on work runs out, a hook whose effects are not kept, or a test that is run: the modules that first ran in it, those they imported in turn at their own module level included, are run again where next imported, holding nothing known, and what the modules that have run hold is given up on. A module run again finds again what it found; each finding is reported once. Not for an import met only while checking a function's definition, which does not run its body (`package_imports_in_a_definition/`, django's `setup()`), unless the function is released before the module runs. |
| 5 | Namespace subpackages (no `__init__.py`) under a package got the wrong module names, and could hide the standard library | `namespace_subpackages/` | The name starts above the outermost package the file is in; a directory without `__init__.py` inside it is part of the name (PEP 420). |
| 6 | A callee's own handler took an exception its caller's handler catches | `callee_handler_takes_callers_exception.py` | A caught failure records which `try` catches it, and every block up to that one stops. |
| 7 | A caught failure did not end a block nested in the `try` (`with`, `if`, an inner `try`) | `caught_failure_does_not_end_nested_block.py` | As row 6. |
| 8 | Context managers that catch, taken to let exceptions through | `with_manager_assumed_to_let_through.py` | A manager that may be one of several of the project's, one of which catches; a parameter; a generator of the project written with `@contextmanager` that wraps its `yield` in a `try` with handlers; and any named `assertRaises...` or `ignored`, may catch. One from a library outside the project is still taken to let exceptions through. |
| 9 | `super().__setattr__("x", v)` was not seen to set `x` | `super_setattr_not_seen.py` | The object is handed to code that is not followed; the unset-attribute check counts the name. |
| 10 | Module attributes set by name from another file, or through `sys.modules` | `module_attributes_set_by_name/` | A module is not known to lack a name if a file sets attributes on it by a name not written out, if any file reaches into `sys.modules`, or, for undefined names, if the file itself does. |
| 11 | What a module's `__getattr__` answered was kept for the whole run | `module_getattr_answer_cached/` | It is asked afresh at each read. |
| 12 | `return`, `break` or `continue` in a `finally` swallowing the exception was not seen | `finally_jump_swallows_exception.py` | Such a `try` is as one with a handler that catches everything and does nothing. |
| 13 | `getattr` and `hasattr` did not run a property's getter, `__getattr__` or `__get__` | `property_getter_skipped_by_getattr_hasattr.py` | They run what reading the attribute runs; `hasattr` on a property is not decided. Running any of them, the object read from is forgotten. |
| 14 | A star import ignored `__all__` | `star_import_honours_all/` | It brings in what `__all__` lists that the module may have; an `__all__` not written out leaves it unknown. |
| 15 | Builtins added by `setattr(builtins, ...)`, `builtins.__dict__` or `gettext.install` | `builtins_added_by_call/` | Counted; added in a way that does not say which, no name is reported undefined. |
| 16 | `with suppress(ImportError):` did not guard what it imports | `suppress_guards/` | It guards as a `try` catching the same would. |
| 17 | Type parameters (`class A[T]`, `type X[T] = ...`) | `pep695_type_parameters.py` | A class's are in a scope its methods see; an alias's value, evaluated only when asked for, is not read. |
| 18 | `-> float` in a stub excluded `int` | `stub_float_return_given_int.py` | `float` is `float \| int`, as PEP 484 has it. |
| 19 | Python 2 branches not recognised: `(3, 0)`, `version_info[:2]`, `hexversion`, `bytes is str`, flags such as `is_py2` | `py2_branch_detection_misses_common_tests.py` | All recognised, and so is a module-level flag set to such a test or a name for `sys.version_info`. |
| 20 | Attributes set in ways the unset-attribute check did not see | `unset_attribute_on_common_idioms.py` | `cls.__new__(cls)` in a class method, a module function bound in the class body, `object.__setattr__`, a private name of a base class; a class with a decorated `__init__` is left alone. |
| 21 | `enum.Enum("Color", "RED GREEN")` checked against `Enum.__new__` | `stub_constructor_ignores_metaclass_call.py` | A standard library class with a metaclass, its own or inherited, is not checked as it is called. |

What these cost:

- A generator, or a generator expression, that is not consumed at once gives `Unknown`
  elements. In the fixtures, `for value in both([1], ["a"])` reveals `Unknown` where it gave
  `Literal[1] | Literal["a"] | None`.
- A module run on only one path of an `if` holds nothing known after it, though it often
  would hold the same either way.
- A `with` on a parameter is taken to maybe catch what its body raises, so nothing in its body
  is reported at the definition.
- One file in a project reaching into `sys.modules` turns off the check for attributes of the
  project's modules everywhere.
- Mutation numbers did not move: 88 of 245 caught by an error in toolz (112 with warnings), 56
  and 84 in peewee, 6 and 8 in the Django app. Django's source still takes 4.1 seconds; the
  first version of row 2 took it to 10, by evaluating each generator expression twice.

## Found by the fourth review

One row per underlying cause. The repro is the file or directory of that name in
`tests/fixtures/review/`. Most were false errors from checks added since the third review:
reading an attribute of exactly `None` used to be `Unknown` and is now an error, so wherever
the checker wrongly believed a value was `None` (rows 7 to 13) a wrong type had become a
false error.

| # | Hazard | Repro | What the checker does now |
| - | ------ | ----- | ------------------------- |
| 1 | Arithmetic with a declared number crashed the checker | `crash_declared_number_division.py` | Divides what the number is declared to be. |
| 2 | Layers of functions that each call the one below twice took 20 seconds | `slow_layered_calls.py` | A file has an allowance for inferring definitions; once it is spent, each further definition gets a small one. 0.8 seconds. |
| 3 | A call through `self` when the method is replaced on the object | `self_call_method_shadowed_on_instance.py` | Not checked when the project assigns an attribute of that name on anything but `self`, on `self` outside a method, or on `self` in a method of a class the object may be of (or one reached through its class), or the class or a subclass was handed to code that is not followed, defines `__getattribute__` or `__new__`, or has bases that are not listed. A class a metaclass makes is checked, as a warning, unless the metaclass's own code writes the method's name as a string (`metaclass_self_calls.py`). A method of an unrelated class that assigns the name on its own `self` does not count (`self_call_name_assigned_elsewhere.py`). |
| 4 | A call through `self` when another class's method comes first for a subclass | `self_call_other_class_earlier_in_mro.py` | Checked against what every class in the family has under the name, not only overrides. `type(name, bases, ns)` hands its bases to code that is not followed. A method reached through its class (`Base.show(other)`) is not checked. |
| 5 | A call through `self` that is written but does not run | `self_call_not_reached.py` | Unchanged, by rule: `flag and self.read(None)` is reported, as `flag and read(None)` always was. An error on a call says the call fails if it is made, not that the line makes it. Only `type::failing-call` claims the call is reached. |
| 6 | `__init_subclass__`, `__class_getitem__` and `__new__` taken for instance methods | `implicit_classmethods_taken_for_instance_methods.py` | They take the class; calls in them through their first parameter are not checked. |
| 7 | What a method called on a declared object does was taken as certain | `declared_receiver_side_effects.py` | The object may be of a subclass: the method is checked against the arguments, as a warning, and what it does is not taken to have happened. |
| 8 | A branch decided by a declared object's `__bool__` or `__len__` | `declared_object_decides_a_branch.py` | A declared value decides no test: not its truth, not `isinstance`, not a comparison. |
| 9 | A declared `None` was not marked as declared | `declared_none_is_not_marked.py` | Marked like any other declared value, so what rests on it is a warning. |
| 10 | `a, b = obj` did not run `__iter__` or `__getitem__` | `unpacking_does_not_run_iter.py` | Unpacking an object may run any of its methods. |
| 11 | A method whose parameters are only `*args` was not run | `method_taking_only_varargs_not_run.py` | The object goes to `*args`; the body has run, without being followed. |
| 12 | Eight more implicit hooks were not run | `implicit_hooks_not_run.py` | `__class_getitem__` on `Class[item]`, `__missing__` on a subscript the class does not answer itself, `__getattr__` through `hasattr`, an object given to a builtin by keyword (`print(file=)`) or to `sum` or `round`, `__del__` after any statement once its class exists, and the `metaclass=` expression. |
| 13 | The reflected operator of a subclass is tried first | `reflected_operator_of_subclass.py` | When the right operand is of a subclass of the left's class with its own reflected method, that one answers. |
| 14 | Dict views were taken for lists | `dict_views_are_lists.py` | `keys()`, `values()` and `items()` give a view (`dict_values[int]`) that shows what the dict holds when it is looked at. |
| 15 | `map` and `filter` were reported where they are made | `lazy_map_filter_reported_at_creation.py` | The function runs when the result is gone through, if it is: no `type::failing-call`. |
| 16 | A requirement was stale when a function local to another is rebound | `stale_requirement_local_function_rebound.py` | A name bound more than once in a function, or rebound through `nonlocal`, is unknown to the definitions nested in it, as a rebound module name already was. By name: a module name spelled the same is unknown to them too. |
| 17 | A module was checked as if it were run first | `module_checked_as_if_run_first/` | Files that no other file imports are run first; the rest are run where they are imported, in the state the importer has made. |
| 18 | Smaller false errors | `class_body_locals.py`, `function_defaults_assigned.py`, `documented_limits_now_false_errors.py` | `locals()` or `vars()` in a class body leaves the class open. `exec` and `eval` forget the module's names; `globals()`, and `locals()` or `vars()` at module level, are those names as a dict, through which what is done is done to them (see [Language](../../coverage/language/)). A function whose `__defaults__`, `__kwdefaults__` or `__code__` is assigned is no longer checked against its definition. What is called in an annotation may run at any time. |
| 19 | A `Protocol`, or an ABC with `__subclasshook__`, was taken for an ordinary class | `annotation_protocol_and_virtual_subclass.py` | Whether a value fits a class with a base outside the project is not known. |
| 20 | The name in an annotation was looked up in the wrong place | `annotation_name_in_wrong_scope.py`, `annotation_qualified_name/` | A name is taken for a class of the module only if nothing else is ever bound to it, in the module or in any class or function in it. A qualified name (`models.Node`) is read only for what it means in `typing`. |
| 21 | A warning that a function returns what it is not declared to, when it always returns a fitting value | `annotation_return_warnings_on_fitting_values.py` | What a function returns is the join of its paths, so the warning is given only when nothing it may return fits. A body with no `return` at all is not warned about for falling off the end. |

What these cost:

- A wrong call through `self` is not reported when the project assigns an attribute of the
  method's name on an object it may be (row 3). At first that was any object, which lost one
  of peewee's 50 caught mistakes; since a method of another class setting the name on its own
  `self` no longer counts, that one is caught again.

- A function declared `-> int` that returns `None` on one path of several is no longer
  warned about (row 21). Pyright reports that; here the join of the paths is not precise
  enough to tell it from a loop that always returns.
- A file that calls `globals()`, `exec` or `eval` has its module names forgotten at that
  point, functions included (row 18). `exec` and `eval` only when given no namespace or one
  that may be the module's (`globals()`, `vars()`, a `__dict__`, `__globals__` or
  `f_globals`): one of their own (`exec(code, {})`) leaves the module alone. Only where the
  call is followed: a function that
  writes through `globals()` and is run without being followed leaves no trace.
- A class that defines `__del__` has what the method rebinds forgotten after every statement
  (row 12).

The reviewer found nothing wrong in: about 150 cases of calls that fail inside the function
(`map` and `filter` aside); about 60 ways a value might wrongly be thought `None`; whether
a value fits an annotation, for the builtin types; the declared mark carried through data;
declarations; classes with bases outside the project; and stale requirements at module
level. It did not try `async` code, packages with relative or circular imports, or declared
values crossing between modules.

## Found by the third review

One row per underlying cause, most serious first. The repro is the file of that name in
`tests/fixtures/review/`.

| # | Hazard | Repro | What the checker does now |
| - | ------ | ----- | ------------------------- |
| 1 | A class called inside syntax that is not modelled was assumed to do nothing | `constructor_in_unmodelled_statement.py` | Its constructor and methods may have run; so may a function called there through a module. |
| 2 | What a parameter must provide was fixed at definition from outer state that can change | `stale_definition_constraint.py` | While a definition is inferred, objects that already exist hold nothing known, and a class's values are not relied on. A requirement is dropped at a call if a class it rested on has changed since. A builtin name the module binds anywhere is not taken for the builtin. |
| 3 | A dunder attribute of a parameter used by name was taken for the syntax it answers | `dunder_attribute_constraints.py` | Reading or calling `p.__dunder__` requires nothing of `p`. |
| 4 | A `return` inside a statement that is not modelled was not seen | `for_else_return.py` | The function may end there, so what follows is not required on every path. |
| 5 | A base class patched after creation left its subclasses closed | `base_patched_subclass.py` | A class is open if any class it inherits from is. |
| 6 | A base outside the project listed before a project mixin: the mixin's `__init__` was used | `external_base_before_mixin.py` | Only the class itself, and its first base while that is a project class, are looked in ahead of an outside base. |
| 7 | `__set_name__` adds attributes to the class that owns the descriptor | `set_name_adds_attr.py` | It may have run: the owning class is open and its attributes are not relied on. |
| 8 | A collection whose alias was lost was exactly known again once emptied | `lost_alias_collection_relearned.py` | An object held by something that is not followed stays unknown whatever is done to it. |
| 9 | A class reached by code that is not followed kept the attributes it had | `class_patched_by_unfollowed_code.py` | None of its attributes is relied on, and calling it gives `Unknown`. |
| 10 | Assigning `__class__` or `__bases__` | `class_reassigned.py` | An object nothing is known about is not known to be of the class it was made as; a class whose `__bases__` was assigned inherits from nothing known. Where the object is one only the running code's variables refer to, and both classes are the project's laid out alike, it is of the new class from then on. |
| 11 | Assigning on a subclass an attribute its base defines | `subclass_attr_shadow.py` | The subclass has the attribute, as `Unknown`. |
| 12 | Class attributes of a class with an outside base or metaclass read as plain values | `external_base_class_attr.py` | A value written in such a class's body is `Unknown`: `enum.Enum` and `typing.NamedTuple` turn them into something else. Its methods are still its methods. |
| 13 | A project function that flows into an unknown value was called with no effect | `function_lost_into_unknown.py` | A function held where the checker no longer names it may run at any time, and so may the methods of an object held there. |
| 14 | Implicit dunders that were neither run nor forgotten | `implicit_dunders_missed.py` | Comparing, hashing, showing and adding up what a container holds run the methods that answer, as do `__next__`, `__index__`, `__format__`, `__getattr__`, `__get__`, `__new__` and `__init_subclass__`. |
| 15 | A lambda's default was an alias the checker did not see | `lambda_default_alias.py` | Treated as a `def`'s default is. |
| 16 | A metaclass `__bool__` or `__eq__` on a class object | `metaclass_bool_eq.py` | A class with a metaclass is not known to be truthy, or unequal to anything. |
| 17 | Two files with the same module name in different directories | `dup_module_names/` | Which one an import means is not known: `Unknown`. |
| 18 | Doubling a string literal exhausted memory | `string_doubling.py` | A string value longer than 4,096 characters is just `str`. |
| 19 | Many levels of "one of several functions" took 20 seconds | `union_callee_fanout.py` | Following each possible callee counts against the work budget: 0.5 seconds. |
| 20 | What a generator or coroutine body requires was reported at the call | `lazy_body_constraint.py` | Not required by a call that does not run the body, nor by a generator expression beyond its first iterable. For a generator function it is since given as a warning, which says it fails when the generator is gone through. |

The reviewer found nothing wrong in: arithmetic folding; about a hundred alias routes through
the object store, including objects made in loops and self-referencing ones; the state at
`return`; depth and budget fallbacks; the operator constraints seen from the argument side
(reflected methods, `total_ordering`, dataclasses, metaclasses, guards); narrowing `None` by
use; scoping; state between files; and odd or very large syntax. It did not try `async` code,
relative or circular imports in packages, or `super()` with patched classes.

Several of these fixes trade precision for safety, and three are worth knowing about:

- A class with an outside base or metaclass (every model, view and serializer in a framework
  application) no longer has the values in its body read as written. Its methods still are.
- A class that is passed to code the checker does not follow, such as a registration call, is
  not relied on at all afterwards.
- Metaclass methods (`__call__`, `__getattr__`) are not followed; calling such a class gives
  `Unknown`. Since the fourth review a metaclass is handed to code that is not followed, so
  what its methods change is forgotten.

## Found by the second review

What the second review found, one row per underlying cause:

| # | Hazard | What the checker does now |
| - | ------ | ------------------------- |
| 1 | A value holding the same sub-value twice doubled in size until the checker did not finish | A type beyond 1,000 nodes becomes `Unknown`. |
| 2 | A constructor that was not evaluated gave an instance with no attributes | The result is `Unknown`. |
| 3 | An attribute set on a parameter through an alias, a closure or `__dict__` was still required | A parameter that gets another name may have attributes set on it, so what is read afterwards is optional. |
| 4 | A class changed by code that is not followed kept its attributes closed | A class handed to such code, or given a new attribute, is opaque. |
| 5 | A list emptied by `*= 0`, `* 0` or `x and []` kept its element type | These give an empty list. |
| 6 | A class passed as a callback was checked against `__init__` despite a metaclass `__call__` | Nothing is required of such a class. |
| 7 | Between files, closure state and attributes added to a class were not forgotten | Both are forgotten before the next file. |
| 8 | A decorator that is not a plain project function was not applied | A decorator is called like any other value. |
| 9 | A dunder the language calls implicitly had no effect | `__len__`, `__bool__`, `__eq__` and the rest are called where the language calls them. |
| 10 | A write through an alias the checker had lost did not reach the object | An object held somewhere the checker no longer names is forgotten. |
| 11 | A loop needing more than eight passes left stale values | A loop that does not settle forgets everything it could have changed. |
| 12 | An abandoned call did not forget the closure state it reaches | It does. |
| 13 | `\|=` and `-=` on a set or dict did not reach other names | They change the object in place. |
| 14 | `nonlocal` two functions up, after everything had returned | Closures find each enclosing function's variables by following the chain of definitions. |
| 15 | Calling a value that may be one of several functions did nothing | Each is called and the results are joined; with more than four, it is a call to unknown code. |
| 16 | `global` declared inside a statement that is not modelled | The declaration is honoured. |
| 17 | An operator that is not modelled (`in`, `%`, a slice, `del o[k]`) did not run the dunder that answers it. Found while documenting row 9, not by the review | An instance read by such syntax is forgotten. `del o[k]` now runs `__delitem__` (see [Objects copied through `__dict__`](../history/the-68/#objects-copied-through-__dict__)), and `%` runs `__mod__` (see [What a loop makes, and what goes through builtins](../history/render/#what-a-loop-makes-and-what-goes-through-builtins)). |
| 18 | A copy of an object taken part way through an expression went stale: `first(a, poke(a))` read `a` as it was before `poke` changed it. Found when moving to the object store | Objects are held by reference, so there are no copies to go stale. |
| 19 | What a function did on a path that returned early was lost: after `if c: g.v = "s"; return`, `g.v` was still `Literal[1]`. Found when moving to the object store | The state after a call is the join of the state at every `return`. |

Fixing these made the checker follow more code, and on Django's source two things then grew
without bound. Both are fixed and have a case in `tests/fixtures/review/`: bookkeeping that
doubled at every join of two paths (`growth_joins.py`), and a bound method stored in a variable
that became a union with one more member each time its object changed
(`registry_decorator.py`).

Beautiful Soup's source (`bs4`) found two more, both from classes whose objects are declared to have
one another (a tree's elements: parent, next, previous, siblings, each one of several classes), and
both with a case in `growth_linked_classes.py`. An object declared to be of such a class was given
what it is declared to have three levels deep, however much that came to: 23,553 types for one
parameter, made again for every call that returns one, which no budget counted. It is now given only
as many whole levels as make up to 1,000 types (`MAX_TYPE_SIZE`), the first always. And joining two
paths folded each group of such objects again by every path of attributes that led to it, up to
eight steps deep; a group is now folded once in a join (`Folding` in `heap.rs`). `bs4` did not
finish in 6 GB; it takes 1.3 seconds and 120 MB.

Known limits that could still give a wrong answer, with no repro yet:

- A context manager from a library outside the project that catches what its body raises,
  and is not named for it, is taken to let exceptions through: an error in its body is
  reported, and what the body requires of a parameter is required.
- An `except` clause naming a class of the project is taken to catch anything, so nothing
  in such a `try` body is reported.
- In a handler, a variable that a function called in the body set and then set back to what
  it was is taken to be unchanged.
- An exception that passes through a `finally` or an `__exit__` on its way out of a function
  runs it; what that changes is not seen by a handler further out.

- A method replaced on one object by code that is not followed (`obj.method = other`) is still
  taken for the class's. What is found through it is a warning, not an error.
- `globals()` or `exec` in a function that is run without being followed, and `setattr` on
  a module, can change anything without a trace.
- A module that two programs import is checked in the state the first of them made.
