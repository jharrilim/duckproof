---
title: Testing
description: Snapshot tests, the check against Python itself, and conformance with the language reference.
---

```bash
cargo test --workspace
```

End-to-end tests live in `tests/tycheck.rs`. Each fixture in `tests/fixtures/` is checked and its
rendered diagnostics are compared to an [insta](https://insta.rs) snapshot in `tests/snapshots/`;
use `reveal_type(...)` in a fixture to pin an inferred type. Review snapshot changes with
`cargo insta review`, or accept them all with `INSTA_UPDATE=always cargo test`.

`tests/ground_truth.rs` checks the checker against Python itself. It runs every single-file
fixture in real Python and requires each type the checker reveals to admit the value Python has
there, and each error it reports to be on a statement that does raise. The snapshots record what
the checker says; this asks whether it is true. Python comes from [`uv`](https://docs.astral.sh/uv/)
(`uv run --no-project python`); without `uv` the test is skipped with a note.

## Conformance with the language reference

`tests/where_it_raises.rs` runs calls that fail in Python and compares the end of each traceback with
the last place shown under the checker's error, which has to be that line.

`tests/spec.rs` measures how much of Python's own definition the checker follows. The programs
in `tests/fixtures/spec/` are organized by section of the
[language reference](https://docs.python.org/3/reference/): `attribute_access.py` for
customizing attribute access (3.3.2: lookup order, `__getattr__`, `__getattribute__`,
`__setattr__`, descriptors, `__slots__`, `delattr` under several names, deleting past a descriptor
with no `__set__` or `__delete__`), `function_definitions.py` for what a `def` runs and
what it does not (8.7), `function_objects.py` for a function as an object, with a `__dict__` of
its own (3.2), `objects_and_references.py` for what code not followed can change
(3.1), `distinct_objects.py` for which objects are one and which are not (3.1, 6.2.5 to 6.2.7), where
a loop makes more of them than are followed one by one, `objects_held_on_trust/` for what a dict
holds where one path knows it and another does not, `closures_across_imports/` for what closures
keep where a module that calls them may have been imported, and from one program to the next
(4.2.2, 7.13), `import_system/` for the import system (chapter 5: where a module runs, the module
cache, packages and submodules, relative imports, cycles, `importlib`, and a module first imported
inside a `__hash__` hook, with what it imports in turn), and `module_object/` for
the module as an object (5.4.4 and 3.3.2.1: its dunders, identity, what it has, its
`__getattr__`). `module_runs_per_program/` is a module imported in several programs (5.3.1, 9.1): Python runs its body in each, so what it did in a program where a registry it fills was not known is not what it does in one where it is, and a module that imports it holds the objects of that program's run. `module_run_after_changes/` is the same module imported by a program that already added to the registry it fills: Python's run adds to what is there. `module_run_imported_by_name/` is a module that imports the storage its settings name, run first in programs whose settings come from the environment and then in one that configures them: there Python imports the one module they name, and a function whose body imports by a name not known does not import at its `def` (8.7). `module_cache/` is what reaching into `sys.modules` can change (5.3.1): an
entry read by its name is the module, code that only reads and hands a module on gives it no
names, `setattr` and writes through `__dict__` on a module, and django's `AppConfig.create`
asking an app module for `default_app_config`. `class_writes_in_functions.py` is a class written from a function body (8.7, 3.3.2): nothing is written until the function runs, then what it sets is there, by a name, by `setattr`, through `cls` and through `type(self)`, and a method that writes its own class by the class's name, run by code not followed (`heapq`); whether the class has a name a function body assigns through a parameter, before and after the function runs, is deleted, is handed to `json.dumps`, or writes through what `json.loads` gave; a function handed to code not followed that writes a class adds that one name, the class's other names and the objects made from it known as before; and a function never called whose body calls a metaclass that assigns on the class it makes, then called. `attribute_access.py` also has an object asked what its `__dict__` holds (`in`, `len`, a truth test), which leaves the object, and what it holds, as they were, `hasattr` on `property`, `staticmethod` and `classmethod` objects, one with an attribute set on it, and `hasattr` on builtin classes, `hasattr` with the name held in a variable or given to a function, and django's `Options` reading the option names its `class Meta` gives, by `hasattr` and `getattr`, with the defaults kept for the rest. `class_namespace/` is what a class statement puts in the namespace (3.3.3.6): `__module__` in the running module and in an imported one, through `type(...)`, through a metaclass that takes it out and hands it on (django's ModelBase) or reads it, after `__name__` is bound again, and bound by the body. `closures/` is closures (4.2.2): called back by code in the module and in another while the run they were defined in is still going (free names, a keyword, a name bound again after the definition, `nonlocal`, two closures sharing a run, a closure in a closure), and after it has returned. `generator_expressions.py` is generator expressions (6.2.8): gone through where they are written (by `tuple`, by `*` in a call), and held and gone through later, where what they read is read as they run: in a function that reads the name once (run there, effects included, or not at all), and at module level, read twice, or read in a loop (not followed: `Unknown`). `call_unpacking.py` is a call that unpacks with `*` (6.3.4): items known one by one, held in a name or written out, into fixed parameters and into `*args`; items of a number not known (a dict's keys, a string, a generator) into a parameter, one with a default, and `*args`; django's app registry given model keys from a generator; `*args` handed on; and an item, a slice and the length of `*args` given items of a number not known. A generator expression assigned to a name before it is unpacked gives items not known. `augmented_assignment.py` is augmented assignment (7.2.1) and the in-place methods (3.3.8): every operator, on a name, an attribute and an item, the target evaluated once, the builtins that change in place and those that do not, and a class's own `__ior__`. `failed_imports/` is a class statement whose metaclass raises (3.3.3, 8.8), and a module whose body raises, imported again once it can run (5.4.1): the import raises, and the next one runs the module afresh. `complete_programs/` is a program beside another script (9.1): what the script's own code and its `__main__` block do, an import by a name not known among it, is not seen from `main.py`, and the modules the script's program imported first do what they did there where `main.py` imports them, and nothing where it does not: a receiver connected, a flag set, an attribute given to a class, a module imported by one imported here, and an object `main.py` changed before the import, which is then not known; what the script's own code gave a class is not there; a function another program handed to code not followed has not been handed on here, nor set an attribute on a class, until `main.py` imports the module that hands it on. Beside it, `marker.py` renames a function, hands a class and a method that writes a class to code not followed, gives a class an attribute under a name not known and calls closures, none of which `main.py` sees; `wrapper.py`, which `marker.py` imports first, renames a function, calls a closure and sets a class attribute by a name not known, which `main.py` sees once it imports it. `import_by_unknown_name/` is an import by a name taken from the environment, beside a script that writes another module's variable, which `main.py` finds as that module's body left it (5.3, `importlib.import_module`), as Django imports its settings, while modules that have run in no program are left: what none of them changes is kept, what one does imported is not known, and an import of one by its name afterwards runs it. A script among them runs there as an import: what it does only in its `__main__` block is kept, and what it does only imported (its `else` block) is not known, there and where the name is the script's. Last, the name is `decorate.py`'s, a module another program imported, which renames a function and gives a class an attribute under a name not known as it runs: both are not known after. Then two names known only in part, by how they end (`f"{prefix}_extra"`) and, relative to a package, how they start (`f".l{name}"`): only modules named so may run, so `registry.mode` stays as `main.py` wrote it. It also imports by its name a module that may have run there, which hands a function to code not followed only before the settings are ready: the function it makes for real is not taken as handed on. `metaclass_determined.py` is the metaclass a class statement picks and what `type(x)` gives (3.3.3.3): classes of the project, of the standard library and built on them, builtin values, the most derived of several, and a metaclass whose base is `type` worked out (`type(unittest.TestCase)`), followed for a class built on `unittest.TestCase`. `module_attribute_by_unknown_name/` reads a module's attribute under a name not known (3.3.2): a function that changes what the module holds, a class that counts, a dict, a package's submodule, and a name that keeps its value. `metaclass_of_unknown_base.py` is a class statement whose base is not known, a parameter or one of two classes: the metaclass it may have is called once for the class, and neither it nor the classes it made before are taken as handed on. `try_statement/` is where a handler starts
(8.4): one that catches only `ImportError` runs only where something in the body may raise it (a
module outside the project, a name a module does not bind, `import_module` with a name not known,
a module that raises as it runs), and not after an import that succeeds, nor one of a module every
build of the Python checked has, of names its stub binds (`failed_imports/`: `from functools import
lru_cache`, `import json`; a name `functools` lacks and `import ssl` may raise); code not followed may
raise anything, and `except Exception` stays entered from everywhere; and a body left part way
through a call, where each object the call stored to is as it was at some moment of the call (a
method that stores and may raise, a store before a certain `raise`, a list filled before one).
A `global` rebound before the raise is not known there (`Unknown` for `5`). `where_a_handler_starts/` is what a
handler, a `finally` body and what follows a `with` that swallows the exception find (8.4, 8.5) after a
call that wrote a class, a dict, an object and a `global` and then raised: on every path or on some,
further down, where the other paths put it back, past a handler that does not match, from a
comprehension, by recursion, and from the body of a module that raises part way (5.4.1). None is wrong;
nearly all are known less exactly or not at all, since the statement may also have raised earlier. `membership.py` is membership tests and the value comparisons they rest on (6.10.1-2),
`value_comparisons.py` `==` and `!=` themselves (6.10.1): objects and classes by identity unless
a class, or for a class its metaclass, defines `__eq__`; numbers exactly; dicts key by key, and
sets known to be empty. A metaclass's own
`__eq__` is not followed yet: those cases are `Unknown`. `narrowing_by_tests.py` is the `if` statement (8.1) with a test of a name holding one of several strings: `hasattr` and methods of `str`, evaluated for each. `abstract_methods.py` is the decorators of `abc` and `typing` that hand back the function they are given, marked. `generic_classes.py` is classes that inherit from `Generic[T]` and from `C[int]` (3.3.3.2, 3.3.5). `super_calls.py` is calls through `super()` that the method reached takes, whichever it is. `changed_out_of_sight.py` is an object changed through something a function body does not know the contents of, and a method replaced under a name not known (3.1, 3.3.2, 3.3.8). `builtin_calls.py` is what builtin functions and methods take. `decorator_evaluation.py` is when decorators are evaluated and applied, and when the name is bound (8.7, 8.8). `weak_dicts.py` is looking keys up in the weak dicts of `weakref`: only the key's hashing and comparing run. `dict_methods.py` is `dict.update` and `d[key] = value` past what is followed key by key (Library Reference, mapping types): no key goes, and keys that are each one of ten strings stay those strings. `identity.py` is identity comparisons
(6.10.3), sentinels made by `object()` among them.
`metaclass_operations.py` is what a metaclass's methods do for its classes (3.3, 3.3.4):
`__instancecheck__` and `__subclasscheck__`, and methods read through the class.
`declared_descriptors.py` is a descriptor declared by an annotation (3.3.2.2): in a class body, where an instance has what its `__get__` gives, one only type checkers are told of included, and on `self`, where the instance holds the object itself.
`attribute_set_by_computed_name.py` is an attribute set by a name worked out as the program runs, found by a read after it (3.3.2): by `setattr`, `__setattr__`, `__dict__` and `exec`, on an item read by an index or slice not known (6.3.3), through `functools.partial(setattr, C)`, and by a function or lambda a library calls.
`setattr_by_name.py` is `setattr` on a class with a name worked out at run time, guarded by
`hasattr`, with django's `lazy` proxy, and on an object reached through any expression, worked out once and in order. `expressions_that_raise.py` is a statement some part of which raises (4.3, 6.16, 8.4), in each place an expression can be written and by each special method a statement runs by itself: the rest of the statement does not run. `one_of_several_not_known.py` is a value that may be a known function, bound method, class, tuple or object, or something not known (3.1, 6.3.4): calling it or writing through it may do what each known one would, and a list that may have been changed still holds what it held. `attribute_set_on_some_paths.py` is an attribute an object has of its own on some paths only, read past plain, data and caching descriptors and `__getattr__` (3.3.2.3), as django's `cached_property` leaves it. `class_names_on_some_paths.py` is a name a class body binds on some paths only, with and without a base that has it (3.3.2, 4.2.1). `writing_to_one_of_several.py` is an attribute set on one of several objects (7.2, 3.1): each has the new value or the one it had. `hooks_on_one_of_several.py` is reading, setting, deleting and asking for an attribute of one of several objects where a descriptor, property, `__setattr__` or `__delattr__` answers for one of them (3.3.2), one that raises among them. `subclass_tests.py` is `issubclass` (Library Reference; 3.3.4) of classes of the project, builtins and the standard library, and of `type(x)`, as django's `lazy_related_operation` asks it. `items_of_either.py` is going through, unpacking and indexing one of several collections, some of them empty (8.3, 6.3.2, 7.2). `classes_made_by_type/` (including a namespace known only by its types, whose keys are each one of a few strings, and one call making classes from different bases) is a class made by
`type(name, bases, namespace)` (3.3.3.3-3.3.3.6), its metaclass run, with keys known and not,
and a base read from a module as django's `models.Model` is: the bases are as they were. It also has a namespace holding functions, one closing over a class, as django's `subclass_exception` makes `DoesNotExist`, and one holding an object of the project and a list: the class holds them, and they are as they were. Last, classes made in a function from what it is given, as django's `BaseManager.from_queryset` makes one, and a second call of the same function, whose class is not yet told apart from the first's. `class_mro_and_bases.py` is a class's `__bases__` and `__mro__` (data model 3.2) and `type.mro()`: one base, several (C3), a metaclass of the project before and after asking, one that defines `mro`, a base from the standard library, `__bases__` assigned, and `inspect.getmro`. `metaclass_new_through_super.py` is a metaclass built on another, whose `super(M, mcs).__new__` is the other's `__new__` (3.3.3.6, Library Reference `super`), one whose metaclass between defines none, one built on two metaclasses where the first's `super(...).__new__` is the second's, `super()` with no arguments in `__new__`, and a class written with `metaclass=` whose metaclass reads what it holds through `inspect.getmro` and `__dict__` (django's `RenameMethodsBase`). `super_with_a_class.py` is `super(C, cls)` with a class (Library Reference `super`): a class method found after `C`, through a subclass too, a static method, a plain function and a value, and a base from the standard library. `dict_subclasses.py` is `collections.OrderedDict` and `collections.defaultdict` (Library Reference, `collections`): made as `dict(...)`, what they are given left as it was, their class through `type()`, `__class__` and `isinstance`, `default_factory`, `==` between them, and `move_to_end`. `class_instantiation_new.py` is calling a class with a `__new__` of its own (data model 3.3.1): one taking `*args, **kwargs` as django's migration operations do, `super().__new__(cls)` in both forms, a `__new__` giving an object of another class or `3`, so that `__init__` does not run, one inherited, an object kept on the class and given each time, and `object.__new__` called outside. `descriptor_subclasses.py` is classes built on `classmethod` and `staticmethod` (Library Reference, the builtins; data model 3.3.2.2): read through a class and an object, `__func__`, and django's `classonlymethod` with a `__get__` of its own handing on through `super()`. `reading_signatures.py` is `inspect.signature` and `inspect.getfullargspec` of a function and of a bound method, which call nothing, a default changed through what is read, a `functools.wraps` wrapper, and registering a tag by its signature as django's `Library.simple_tag` does. `loops_over_known_items.py` is a `for` over a tuple and over `reversed` of one (8.3, Library Reference `reversed`), django's collecting of fields along an `__mro__`, and an iterator held first. `tuple_constructor.py` is `tuple(iterable)` (Library Reference, `tuple`): of nothing, a tuple, a list, a string, a list in a variable, a generator whose filter is false, and django's `tuple(... for x in parents if ...) or (ObjectDoesNotExist,)`. `weak_references.py` follows the Library Reference for `weakref`: references called, a
bound method by `WeakMethod`, `finalize`, and django's `Signal.connect`. `default_values/` is default parameter values, evaluated when the `def` runs (8.7), with
django's settings falling back on a module given by default, an object of the program as a default (django's `create_permissions(..., apps=global_apps)`), changed through a call that leaves it out, shared by every call, and read through `__defaults__`. `introspection.py` follows the Library Reference for listing what an object has: `dir()` and
`inspect.getmembers`, with django's `Manager.from_queryset` as a whole.
`subscript_assignment.py` is putting values in, and taking them out of, a dict or list under a key not known (7.2): what is put in is kept as it is, django's registry and the memo of `copy.deepcopy` among them, and what the dict held under its other keys is there still. `class_from_namespace.py` is making a class with `type(name, bases, namespace)` (3.3.3) from a namespace whose names are all known, or not all, as django's `from_queryset` does. `class_assignment.py` is assigning an object's `__class__` (data model, `object.__class__`), as django's `Field.__copy__` does, between classes laid out alike and otherwise, and to an object another holds. `object_dict.py` is assigning an object's `__dict__` (data model, `object.__dict__`): the dict itself becomes its namespace, shared with whatever else holds it. `copy_protocol.py` is copying (`copy`) through a class's `__copy__` and `__deepcopy__`, with django's `Field` hooks, the memo, and a hook that keeps it. `thread_local.py` is thread-local data (`threading.local`, and `_threading_local`'s, written in Python): what is set on it, by name and through `setattr` as django's connections are, is there and nothing else is, with a class built on it. `formatted_strings.py` is a string built from text written out and values not known (2.4.3, 6.7, printf-style formatting, `str.format`): it starts and ends with that text, and what that decides is known. `text_sequences.py` follows the Library Reference rather than the language
reference, for strings: building one from pieces (`%`, `str.format`, f-strings, `join`),
taking one apart, the methods of `str`, and the formatting that raises; so does
`functools_wrappers.py`, for what `functools` makes of a function (`lru_cache`, `cache`,
`cached_property`, `partial` (several arguments, keywords given again, a partial of a partial, `args`, and keywords handed on with `**` as django's `lazy_related_operation` hands them), `update_wrapper`, with a class wrapped and the names given by keyword as django's `View.as_view` gives them, and `cache_clear` and `cache_info` on a cached function and a cached method, as django's app registry clears its cache), with descriptors of the standard library read
through an object (3.3.2.3), `iterators.py`, for the iterators builtins and `itertools.chain` make ("Iterator Types"): made from a list, set or dict, they give what was added to it or put in its places after they were made, in a loop over them too, and going through django's model fields with `chain` keeps them, and `bisect_module.py`, for `bisect` and `insort`: the list and
the item only compared by `<`, the item put in the list, and django's model options keeping their
fields sorted. A directory is a
program whose `main.py` imports the rest. It is checked last: every other file of the directory
that nothing imports is a program of its own (9.1), checked before it, and must leave nothing of
what it did in `main.py`'s program.

Each `reveal_type` carries what Python determines there:

```python
reveal_type(d.shared)  # expect: Literal["base"]
```

The test records in a snapshot, for each, whether the checker matches it, leaves it unknown,
or knows it less exactly (`bool` for `Literal[True]`). That snapshot is the conformance report:
its first line counts each, and its diff shows what a change did. Python then runs every
program twice, through `tests/ground_truth.py`, to confirm both the expectations and what the
checker said. Only a disagreement with Python fails the test, so a gap is recorded rather than
hidden, and a soundness bug is not.

When work on real code turns up a gap in an area of the language, add that area's cases here,
from the reference, rather than only the one case found.

## Mutation runs

The tests ask whether what the checker says is true; mutation runs ask whether it notices a
mistake. `scripts/mutation/mutate.py` injects one mistake at a time into a copy of a project, of
the kinds an agent makes while editing (an argument dropped or added, a keyword or attribute
misspelt, two arguments swapped, a function renamed where it is defined), and checks each copy.
Run against the project's own tests too, only mistakes that really break something are counted.

```bash
uv run --no-project python -I scripts/mutation/mutate.py <copy>/toolz target/release/duckproof --tests <copy> > toolz.jsonl
uv run --no-project python -I scripts/mutation/summarize.py toolz.jsonl
uv run --no-project python -I scripts/mutation/why.py <copy>/toolz toolz.jsonl
```

`scripts/mutation/rounds.sh` checks the same mutants of toolz, peewee, bottle and Flask in
parallel, each worker on its own copy, and compares two binaries. `quick` takes peewee's 68 (see
[The 68](../history/the-68/)) with its tests rather than all 294, for while a change is worked on;
`full` is for the numbers. Rounds are slow and take every core, so they are no longer part of
checking a change: the spec report, the tests, the yardsticks and instructions are. Run one
when it is asked for, and write a mistake class it shows the checker missing as a fixture or
spec case, which the tests then keep.

```bash
MUTANTS=<copies> scripts/mutation/rounds.sh quick target/release/duckproof new old
MUTANTS=<copies> scripts/mutation/rounds.sh full target/release/duckproof new old
```

## The gate

`dev` moves only to a commit that passes `scripts/loop/gate.py`, which compares it with the commit
`dev` is at:

```bash
python3 -I scripts/loop/gate.py ~/.cache/duckproof-gate
```

- Every test passes in a clean checkout, and clippy says nothing more than it did.
- Nothing newly said of working code is wrong: 45 packages and the standard library, pinned by hash
  in `sources.json`. Each new error is read, and those that are right are listed with why in
  `reviewed.jsonl`; any other fails the gate.
- No planted mistake that was caught in toolz or peewee is missed. A new catch counts only if the
  error is about the mistake: on its line, or naming what it misspells. A false error on the project
  as it is would otherwise be counted at every mistake in it.
- Checking takes at most 1% more instructions than before (counted by `valgrind`).

The mistakes are recorded in `scripts/loop/planted/`, with whether each broke the project's tests, so
the gate only has to run the checker. A third project, boltons, is held out: the gate gives only how
many of its mistakes are caught. If that stands still while toolz and peewee go up, the work is being
fitted to those two.

`/loop /close-gaps`, in Claude Code, works through the gaps on its own, a rule of Python at a time,
and moves `dev` when the gate passes. What it does in each round, and when it stops to ask, is in
`.claude/skills/close-gaps/SKILL.md`; what it has done is in `scripts/loop/log.md`.
