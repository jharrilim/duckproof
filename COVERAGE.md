# Coverage

What duckproof models today and what it does not. Use it to pick what to work on next, and update
the row when a feature lands.

**Status:** `Yes` is modelled. `Partial` is modelled with the limits in the notes. `No` is not
modelled.

Anything not modelled is `Unknown`, which is compatible with everything, so a `No` normally means
a missed check rather than a wrong one. Rows marked **Hazard** are the exceptions: places where
the checker can reason from something false; they are collected under Known hazards.

## Yardsticks

Real projects, chosen to be unlike each other. Re-measure them after a feature lands:

```bash
cargo run --release -- check <path>
cargo run --release -- signatures <path> --output-format json
```

### toolz: a functional library

[toolz](https://github.com/pytoolz/toolz) at `451af60`, `toolz/` without its tests. Functions and
iterables, almost no classes or mutable state. Last measured after the third round of hazard
fixes. Subscript and operator constraints took the constrained parameters from 97 to 104; no
longer counting a `__dunder__` read by name (`__doc__`, `__name__`, `__class__`) as a requirement
took them to 98.

| Measure                                   | Result    |
| ----------------------------------------- | --------- |
| Diagnostics reported                      | 0         |
| False positives                           | 0         |
| Parameters with an inferred constraint    | 107 of 305 |
| Functions with a known return type        | 46 of 161 |

### Django itself: a stress test

Django 1.10.5's own source, 849 files and about 122,000 lines. It is not something to check for
errors; it shows whether the checker survives a large, dynamic codebase and how long it takes.

| Measure                                   | Result       |
| ----------------------------------------- | ------------ |
| Time                                      | 2.8 seconds  |
| Diagnostics reported                      | 0 errors, 1 warning |

Before the work budget and shared state went in, this crashed, and once the crash was fixed it
took 138 seconds. The second round of hazard fixes took it to 250 seconds before the two causes
described under Known hazards were found, and 3.1 seconds after. Moving objects into a store
brought it to 2.1, and later work to 1.6. Following the bodies of `try` and `with` took it
to 9.6 seconds, for two reasons that were then fixed: a copy of a path's state copied the
table of every module's variables, and a function that calls itself from a comprehension
fanned out almost for free under a budget counted in statements. It is 3.6 seconds with
them followed, which is more code checked than before.

A performance review then took it to 2.9 seconds, and peewee from 7.2 to 3.5, and Ansible from
10.2 to 5.4, with every finding unchanged. Each branch of the tree of objects records which kinds
of object are somewhere under it, so forgetting the objects of one class no longer visits all of
them; joining two paths skips a frame the two have equal; and what a name means in a stub is
worked out once. Copying less of what copies of a path's state share took it to 2.8, peewee to
3.1 and Ansible to 4.7: a join reads the other path's frame rather than taking a copy of it, and
a change that changes nothing (reading an attribute of something that is not a parameter, say)
no longer copies the frame it would have changed.

Checking the application below together with Django's source takes 3.6 seconds for 892 files.
Of the application's 35 inheriting classes, 2 stop being opaque (the `AppConfig` subclasses, whose
constructor is then checked against Django's). The models have a metaclass, and the serializers
and views inherit from REST framework, which was not included.

### peewee: classes that call their own methods

[peewee](https://github.com/coleifer/peewee) at `8b492002`, `peewee.py` alone: 9,595 lines, 181
classes, 1,157 functions and no annotations. Ordinary object-oriented code, where methods call
methods on objects the project makes. Its own 1,884 tests run in five seconds, so it is also
the best measure of whether mistakes are caught (see Does it catch mistakes?). Added after
calls that fail inside the function were reported.

| Measure                                   | Result       |
| ----------------------------------------- | ------------ |
| Diagnostics reported                      | 0 in `peewee.py`; 1 in the whole repository |
| Time                                      | 0.15 seconds |
| Parameters with an inferred constraint    | 917 of 2,549 |
| The same, not counting `self`             | 267 of 1,508 |
| Functions with a known return type        | 444 of 1,157 |

The one diagnostic in the whole repository (102 files, 3.1 seconds) is real: its analytics
example still calls `Clause`, which `from peewee import *` stopped providing in peewee 3, so
`Report._referrer_clause` raises `NameError` when it runs.

### bottle: a fresh yardstick

[bottle](https://github.com/bottlepy/bottle) 0.12.25, `bottle.py`: 3,809 lines, untyped, written
for Python 2 and 3, and new to the checker: every check added up to the fifth review was
written with the three yardsticks above open, and none with this one. Its tests need Python
3.12 (they import `cgi`); the mutation runs leave out `test_server`, which starts real servers
and takes 24 seconds.

| Measure                                   | Result       |
| ----------------------------------------- | ------------ |
| Diagnostics on `bottle.py`                | 0            |
| Diagnostics on the whole repository (34 files) | 2 errors, both real |
| Time                                      | 0.04 seconds |
| Parameters with an inferred constraint    | 274 of 679   |
| Functions with a known return type        | 142 of 346   |

The two errors are in bottle's own tests: `test_mount.py` calls `unittest.main()` without
importing `unittest`, and `test_wsgi.py` calls `touni`, which it never imports (the test passes
anyway: the `NameError` is a 500 too). Checking it first found five false errors, all fixed:
`except sqlite3.IntegrityError, e:` in a Python 2 plugin read `e` instead of binding it, and
three `1/0` written into test handlers to make them fail were reported as divisions by zero; a
division by a zero written out is now left alone. And the mutation run below found that a
`py3k` test hid every standard library name: the Python 2 branch calls `eval`, which forgets
the module's names, and the checker followed both branches. A test that is certainly true or
false on Python 3 now has only its Python 3 branch followed.

Of 272 mistakes injected, 206 broke the tests. Caught: 35 by an error (17%), 85 by an error or
a warning (41%); pyright 143 (69%), ruff 8. Five are caught by duckproof alone, all `None`
passed where it is used; 58 by none of the three, 18 of them swapped arguments. Of the 66
mistakes the tests did not notice, duckproof reported 16, all real: misspellings in the server
adapters and the reloader, and calls of `depr` with the wrong number of arguments, on paths
the tests do not run.

### Flask: a second fresh yardstick

[Flask](https://github.com/pallets/flask) 0.12.5, the `flask` package: 21 files, about 6,500
lines, untyped, written for Python 2 and 3, with decorators, context-local proxies and class-based
views. Its tests run on Python 3.9 with the Werkzeug 0.16, Jinja2 2.11, MarkupSafe 2.0,
itsdangerous 1.1 and click 7 of its time, and without pytest's assertion rewriting (Flask 0.12
asks the import hook that loaded it for `is_package`, which pytest's lacks): 382 of 387 pass.

| Measure                                   | Result       |
| ----------------------------------------- | ------------ |
| Diagnostics on the `flask` package        | 0            |
| Diagnostics on the whole repository (67 files) | 0 (1 syntax error in a Python 2 script before Python 2 was parsed) |
| Time                                      | 0.03 seconds |
| Parameters with an inferred constraint    | 224 of 610 (75 of 379 not counting `self`) |
| Functions with a known return type        | 127 of 324   |

`scripts/flaskext_compat.py` is Python 2 only (`raise exc_type, exc_value, tb`). It got a syntax
error until Python 2 was parsed; now it is checked, and nothing is wrong in it.

Of 270 mistakes injected, 184 broke the tests. Caught: 46 by an error (25%), 81 by an error or
a warning (44%); pyright 109 (59%), ruff 6. Seven are caught by duckproof alone, all `None` passed
where it is used; 68 by none of the three, 20 of them swapped arguments. Of the 86 mistakes the
tests did not notice, duckproof reported 17, all real, on paths the tests do not run. (The first
count, 182, missed two mutants that make `import flask` fail: the runner counted failing tests,
not test files that could not be collected. A may-fail warning pointed at one of them.)

Three standard library misspellings pyright caught and duckproof did not were inside operations
the checker did not model (`codecs.BOM_UTF16_BE` in an `in` test against a tuple,
`os.path.getsize` in a `%` format), whose operands were not looked at. Now an operation that is
not modelled (`% // **` and the like, `in`, chained comparisons, slices, f-strings) has its
operands checked as any other expression; what it gives is `Unknown`. That took Flask from 77 to
79 and peewee from 84 to 86, and made two revealed types in the fixtures exact. A misspelling on
the left of a slice assignment (`sys.meta_path[:] = ...`) is still not seen: that is a
statement the checker does not model.

### Calls that may fail

A call that fails on some paths through what it calls, for the arguments it is given, gets a
`type::may-fail` warning: past a test of unknown outcome, or in a loop. Measured on the five
codebases with tests, it adds 8 catches: Flask 79 to 81, bottle 83 to 85, toolz 112 to 116,
peewee and the Django app unchanged. Five of them pyright does not report, all `None` passed
where it is used on some path. It caught none of the swapped arguments, the largest group no tool
catches: a swapped argument rarely fails in the function it is passed to. On the six codebases
unchanged it gives one warning, an honest one: Django's test client calls
`login(request, user)`, which reads `request.user` on the path where `user` is `None`.

Getting there took four fixes, each found as noise on the yardsticks: a loop inside a followed
call now has the pass that reports (before, nothing failing in such a loop was seen, at the cost
of toolz taking 0.09 seconds rather than 0.07); a function defined, and a generator expression
or `map` built, while a call is followed are not counted against the call; and `isinstance` is
decided for an object of a project class against builtin classes and tuples of classes, and for
a builtin value against any class.

### django-realworld-example-app: a framework application

[django-realworld-example-app](https://github.com/gothinkster/django-realworld-example-app) at
`29c9d42`, without its migrations. Django and REST framework: classes that inherit from the
framework, methods the framework calls. Last measured after the third round of hazard
fixes, which dropped one parameter whose only requirement was `__class__`.

| Measure                                              | Result    |
| ---------------------------------------------------- | --------- |
| Diagnostics reported                                 | 0         |
| False positives                                      | 0         |
| Parameters with an inferred constraint               | 71 of 142 |
| The same, not counting `self`                        | 29 of 82  |
| Functions with a known return type                   | 12 of 66  |

Signatures are informative here (`request: Protocol[user, data]`,
`instance: Protocol[created_at]`), but `check` has little to check, for reasons that are all in
the tables below. Its 46 imports between project files are followed.

| What the code does                                               | How much        | Why nothing is checked      |
| ---------------------------------------------------------------- | --------------- | --------------------------- |
| Classes inherit from the framework, directly or through a project class | 35 of 42 classes | A class with a base outside the project is opaque. |
| Calls are methods on framework objects (`self.x.filter(...)`)    | 213 of 289 calls | The receiver is `Unknown`.  |
| Names come from Django and REST framework                        | 59 imported names | No stubs.                   |
| Entry points are called by the framework, not by project code    | every view and serializer method | No call site to check arguments at. |

### Ansible 1.9.6: a Python 2 yardstick

[Ansible](https://pypi.org/project/ansible/1.9.6/) 1.9.6, the `ansible` package from its PyPI
sdist: 449 files, about 108,000 lines, Python 2 only. 194 of its files do not parse as Python 3
(Python 3.12's own parser), with `print` statements, `except Error, e:`, octal literals and the
like. No Python 2 interpreter was at hand to run it.

| Measure                       | Result                                                       |
| ----------------------------- | ------------------------------------------------------------ |
| Files that do not parse       | 0 (2 before `\U` in Python 2's `str` was no escape)          |
| Time                          | 4.7 seconds                                                  |
| Errors                        | 166: 154 from Ansible's snippets (below), 12 real bugs      |
| Warnings                      | 84: 81 `name::maybe-unbound`, 3 on one real bug              |

The snippets: Ansible 1.9 pastes `module_utils/*.py` into the text of each module before
running it, so a snippet reads `os` or `module` from the module it is pasted into, and 6 modules
have `#<<INCLUDE_ANSIBLE_MODULE_COMMON>>` where their import would be. As files, they raise
`NameError`, as reported: 143 undefined names in the snippets and 11 in those modules.

The 12 errors outside them are all real, each raising on a path that runs:

| Where                                        | Bug                                               |
| -------------------------------------------- | ------------------------------------------------- |
| `cache/jsonfile.py:124`                      | `cachefile` is not defined in `contains`          |
| `runner/__init__.py:1320`                    | `basetmp` is not defined in `_make_tmp_path`      |
| `runner/shell_plugins/sh.py:58` (2)          | `time` and `random` are not imported              |
| `runner/action_plugins/assemble.py:152`      | `xfered` is assigned only in the other branch     |
| `modules/extras/notification/flowdock.py:152` | `item` is read before the loop that assigns it   |
| `modules/core/cloud/openstack/nova_compute.py:497` | `_delete_floating_ip_list` is not passed `nova` |
| `modules/extras/source_control/github_hooks.py:91, 103` | `_list` is not passed `module`         |
| `modules/extras/cloud/misc/virt.py:166, 169` | `self.suspend(self.conn, vmid)`: one argument too many |
| `modules/extras/cloud/lxc/lxc_container.py:1479` | `AnsibleModule(required_if=...)`, which 1.9's `AnsibleModule` does not take |

The warnings on `rpm_key.py` are a real bug too: `self.json_fail` is never defined. Of 9
`maybe-unbound` warnings sampled, 1 is a real bug (`expiry_age` in `cache/memcached.py`, unset
when the timeout is 0) and 8 depend on input (an option with two choices, the output of
`sysctl`).

Before the fixes it led to: 60 warnings resting on Python 3's stubs (`urllib.urlencode`,
`collections.Hashable`, `pipes` removed in 3.13) in files that parse as Python 3 but are of
the Python 2 package, now left alone for the whole package; and 2 false errors on `e` in
`except IndexError, e:`, which Python 3.14 parses as catching a tuple and so read `e` where the
function binds it elsewhere, now parsed as Python 2.

## Does it catch mistakes?

The yardsticks above show the checker is quiet on working code. This one asks the other
question: when a mistake is made, of the kind an agent makes while editing, is it reported?
`scripts/mutation/mutate.py` injects one mistake at a time into a copy of a project and runs
`check` on it. For toolz each mistake is also run against toolz's own tests, so only mistakes
that really break something are counted.

```bash
uv run --no-project python -I scripts/mutation/mutate.py <copy>/toolz target/release/duckproof --tests <copy> > toolz.jsonl
uv run --no-project python -I scripts/mutation/summarize.py toolz.jsonl
uv run --no-project python -I scripts/mutation/why.py <copy>/toolz toolz.jsonl
```

The numbers given for each round since are taken with `scripts/mutation/rounds.sh`, which checks
the same mutants in parallel (`parallel.py`, each worker on its own copy of the project, with
what a serial run gives row for row): each project's file alone, and peewee with its own tests.
`quick` checks peewee's 68 (see What neither duckproof nor pyright catches) with its tests
rather than all 294, for while a change is worked on; `full` is for the numbers.

```bash
MUTANTS=<copies> scripts/mutation/rounds.sh full target/release/duckproof new old
```

Measured after declarations were read, up to 30 mistakes of each kind, chosen with a fixed
seed:

| Mistake                                         | toolz: caught, of those that broke its tests | Django app: caught, of those made |
| ----------------------------------------------- | -------------------------------------------- | --------------------------------- |
| Drop a required argument                        | 18 of 30                                     | 1 of 2                            |
| Pass one argument too many                      | 19 of 28                                     | 1 of 4                            |
| Misspell a keyword argument                     | 2 of 2                                       | 0 of 1                            |
| Pass `None` for the first argument              | 5 of 23                                      | 0 of 3                            |
| Swap the first two arguments                    | 1 of 28                                      | 0 of 3                            |
| Misspell an attribute read on `self`            | 0 of 30                                      | 0 of 30                           |
| Misspell an attribute read on an imported name  | 0 of 28                                      | 0 of 30                           |
| Misspell an attribute read on anything else     | 0 of 30                                      | 0 of 30                           |
| Misspell an attribute where `__init__` sets it  | 0 of 18                                      | none to make                      |
| Rename a function where it is defined           | 0 of 28                                      | 0 of 30                           |
| **All**                                         | **45 of 245 (18%)**                          | **2 of 133 (2%)**                 |

No mistake was reported that toolz's tests did not also fail on: 0 false alarms in 263.

The checker catches a wrong number of arguments well, and little else. Why each miss was
missed, estimated from the source:

| What would have caught it                                   | toolz | Django app |
| ----------------------------------------------------------- | ----- | ---------- |
| An undefined name, or an import of a name a project module does not have (a renamed function is still called by its old name) | 28 | 13 |
| An attribute no method of a project-only class ever sets    | 44    | 0          |
| An attribute a project module or class does not have, read through an imported name | 21 | 10 |
| Stubs: the class has a base outside the project, or the name is from outside it | 11 | 50 |
| Not analysed: wrong arguments that only fail inside the call, attributes of values of unknown type | 96 | 41 |
| Nothing: the renamed function is never referenced in the project | 0 | 17 |

Measured again after calls that fail inside the function were reported
(`type::failing-call`): unchanged, 45 of 245 and 2 of 133. None of the missed wrong-argument
mistakes fails in the function the argument is passed to. `getter(None)` returns a function
that fails when it is used; `_merge_sorted_binary(None)` is a generator that fails when it is
advanced; `tail(seq, 1)` fails inside `collections.deque`. toolz is close to a worst case for
this, being made of lazy and higher-order functions, and the Django app has almost no calls
between its own functions. A project of ordinary classes and functions that call each other
would say more, and neither yardstick is one.

Measured again after calls through `self` were checked: peewee went from 31 to 49 of 243
(20%), the Django app from 2 to 5 of 133, and toolz stayed at 45 of 245. In peewee a wrong
number of arguments or a misspelled keyword is now caught 46 times in 72, up from 28. Ten
more were reported that peewee's tests did not fail on; all ten are real, in methods for
MySQL and Postgres that its SQLite tests do not reach. Checking what the method requires of
its arguments as well took peewee to 50, the one more being a `None` that pyright does not
report. After the fourth review's fixes toolz is still at 45 and the Django app at 5, and
peewee is at 49: the one lost is a dropped argument in `self._path(keys)`, a name the file
also assigns as a plain attribute on other classes, so the method may have been replaced.
Following the bodies of `try` and `with` took peewee to 53 and toolz to 46, with the Django
app still at 5; the four more in peewee are wrong calls inside `with` blocks. Modelling
`staticmethod`, `classmethod` and `property` changed none of the three: peewee's class
methods are on its model class, which has a metaclass, and what is called there is not
checked. Nor did generator types, which were expected to: of the 18 `None` arguments
still missed in toolz, the ones passed to a generator function fail inside the standard
library (`islice`, `chain.from_iterable`) or in a call the function makes to itself,
neither of which says what it requires. Of the 199 mistakes still missed in toolz, 134 are
a misspelled attribute or a renamed function. Reporting undefined names and imports of names a
project module does not define took toolz from 46 to 68, peewee from 53 to 56 and the Django
app from 5 to 6, all renamed functions. Pyright reports those too, so what only duckproof
catches is unchanged (6 in toolz, 3 in peewee). The Django app gained 1 where 13 were
estimated: the rest are referred to as attributes (`views.something`), which is the next
check. One more is reported in toolz on a mistake its tests do not catch: the renamed
function is used only on Python 3.14, which the tests did not run on. Reporting attributes a
project module or class does not have took toolz from 68 to 88: `toolz.curried` reads
`toolz.curry` and the like while `toolz` is still being imported, and `toolz` has a
`__getattr__` that raises for every name but `__version__`. Seven of those pyright does not
report, since it takes the `__getattr__` to answer any name, so 13 in toolz are now caught by
duckproof alone. Peewee and the Django app did not move: what they misspell is an attribute of a
module of the standard library or a framework (`json.loads`, `models.CharField`), which needs
stubs. Warning about attributes a method reads from `self` that no class the object may be of
sets added 17 in toolz and 9 in peewee, as warnings: 105 of 245 and 65 of 243 caught by an
error or a warning. Pyright reports all of these too. In peewee it would be 20 if classes with
a method that raises `NotImplementedError` were checked, but such a class is meant to be
completed by subclasses, often outside the project. No warning is given on the four
yardsticks.

Building typeshed's standard library stubs in, and warning about names a module of the
standard library does not have, took peewee from 65 to 84 caught by an error or a warning,
toolz from 105 to 109 and the Django app from 6 to 8: `json.laods`, `decimal.Decimal_x`. Four
in peewee are now caught by duckproof alone. The one warning in Django's source is for
`cgi.valid_boundary`, which exists but is undocumented, so typeshed leaves it out; it is the
cost of trusting stubs, and why these are warnings. Django 1.10 is written for Python 2 and 3
both, and five more warnings were on names only Python 2 has (`sys.maxint`, `os.getcwdu`), on
paths only Python 2 takes; those paths are now left alone. The stubs add 2.9 MB to the binary.
Reading the signatures in them took toolz from 109 to 112, all three caught by duckproof alone (16
now): `None` passed to a function that hands it to `itertools.chain.from_iterable`, and two
arguments swapped where one ends up in `itertools.islice`. Peewee and the Django app did not
move.
The tables below were measured before these changes.

### Beside ruff and pyright

The same mistakes, given to ruff 0.17.6 (default rules) and pyright 1.1.414 (default settings),
both run through `uvx` by `mutate.py --tools`. A tool catches a mistake if it reports
something it did not report on the unchanged project.

```bash
uv run --no-project python -I scripts/mutation/mutate.py <copy>/toolz target/release/duckproof --tests <copy> --tools > toolz.jsonl
uv run --no-project python -I scripts/mutation/compare.py toolz.jsonl
```

toolz, the 245 mistakes that broke its tests:

| Mistake                                         | n   | duckproof | ruff | pyright | Only duckproof | None of them |
| ----------------------------------------------- | --- | ------- | ---- | ------- | ------------ | ------------ |
| Drop a required argument                        | 30  | 18      | 2    | 27      | 0            | 3            |
| Pass one argument too many                      | 28  | 19      | 0    | 25      | 0            | 3            |
| Misspell a keyword argument                     | 2   | 2       | 0    | 2       | 0            | 0            |
| Pass `None` for the first argument              | 23  | 5       | 0    | 0       | 5            | 18           |
| Swap the first two arguments                    | 28  | 1       | 0    | 0       | 1            | 27           |
| Misspell an attribute read on `self`            | 30  | 0       | 0    | 30      | 0            | 0            |
| Misspell an attribute read on an imported name  | 28  | 0       | 0    | 21      | 0            | 7            |
| Misspell an attribute read on anything else     | 30  | 0       | 0    | 23      | 0            | 7            |
| Misspell an attribute where `__init__` sets it  | 18  | 0       | 0    | 12      | 0            | 6            |
| Rename a function where it is defined           | 28  | 0       | 22   | 26      | 0            | 2            |
| **All**                                         | 245 | 45 (18%) | 24 (10%) | 166 (68%) | 6        | 73           |

| On the unchanged project                        | duckproof | ruff | pyright |
| ----------------------------------------------- | ------- | ---- | ------- |
| Findings on toolz as it is, which works         | 0       | 140  | 223 errors |
| Findings on the Django app as it is             | 0       | 52   | 59 errors, all imports it cannot resolve |

The Django app: duckproof 2, ruff 2 and pyright 10 of 133. Django and REST framework were not
installed where this ran, so pyright could see no more of them than duckproof can; with them
installed it would do better, and this says little about it.

peewee, the 243 mistakes that broke its tests (of 294 made in `peewee.py`):

| Mistake                                         | n   | duckproof | ruff | pyright | Only duckproof | None of them |
| ----------------------------------------------- | --- | ------- | ---- | ------- | ------------ | ------------ |
| Drop a required argument                        | 23  | 8       | 1    | 23      | 0            | 0            |
| Pass one argument too many                      | 27  | 11      | 0    | 27      | 0            | 0            |
| Misspell a keyword argument                     | 22  | 9       | 0    | 22      | 0            | 0            |
| Pass `None` for the first argument              | 18  | 2       | 0    | 0       | 2            | 16           |
| Swap the first two arguments                    | 22  | 0       | 0    | 2       | 0            | 20           |
| Misspell an attribute read on `self`            | 28  | 0       | 0    | 26      | 0            | 2            |
| Misspell an attribute read on an imported name  | 24  | 0       | 0    | 23      | 0            | 1            |
| Misspell an attribute read on anything else     | 24  | 0       | 0    | 8       | 0            | 16           |
| Misspell an attribute where `__init__` sets it  | 28  | 1       | 0    | 20      | 0            | 8            |
| Rename a function where it is defined           | 27  | 0       | 3    | 11      | 0            | 16           |
| **All**                                         | 243 | 31 (13%) | 4 (2%) | 162 (67%) | 2      | 79           |

Two mistakes duckproof reported did not fail a test; both are real, in code the tests do not
reach (a deprecation branch, and a MySQL-only method).

What this shows:

- pyright catches about two thirds on both libraries, and far more than duckproof: every kind
  of misspelled attribute, which duckproof catches none of.
- duckproof does worse on peewee than on toolz at what it is best at, a wrong number of
  arguments: 28 of 72, against 39 of 60. The reason is one thing. Of the 72, 33 are calls
  through `self` (`self._typed_cast('int')`), and duckproof caught none of those: inside a
  method, `self` is a parameter like any other, of which nothing is known, so
  `self.method` is not looked up in the class. Of the 39 plain calls it caught 28.
- duckproof's catches that neither of the others makes are all one kind: an argument that is
  the wrong thing for what the unannotated function does with it (`None` where it is looped
  over, a number where a sequence is expected). Six in toolz, two in peewee. pyright caught
  2 of the 91 `None` and swapped-argument mistakes across both, since nothing declares what
  those parameters are.
- pyright reports 223 errors on toolz and 246 on peewee before anything is changed, and ruff
  140 and 306 findings; duckproof reports none on either. Catches are counted by what is new,
  which is what a reader would have to pick out.
- About a third are caught by none of the three: 73 of 245 and 79 of 243. In both, most are
  wrong or swapped arguments, or attributes of values whose type nothing knows.

### What pyright reports on code that works

The catches above count only what is new after a mistake. Someone without an unchanged
copy to compare against, such as an agent working in the code, sees everything. So every
error pyright 1.1.414 reports on the unchanged yardsticks was sorted by hand, by reading
the code. That is 795 errors in all. Pyright was set up as a user would set it up:
- it runs from the project root, so the project's own imports resolve;
- for Flask, it uses a Python 3.9 environment with Flask's dependencies installed.

Every error put down as a bug was then run.

| Project        | pyright errors | False alarm | Fair complaint, cannot fail | Guarded (other version, optional dependency) | Missing dependency | Test doing it on purpose | Real bug   | duckproof errors |
| -------------- | -------------- | ----------- | --------------------------- | -------------------------------------------- | ------------------ | ------------------------ | ---------- | -------------- |
| toolz          | 223            | 193         | 9                           | 9                                            | 7                  | 4                        | 1          | 0              |
| Flask 0.12     | 108            | 78          | 6                           | 14                                           | 0                  | 0                        | 10 (2 bugs) | 0             |
| peewee.py      | 246            | 192         | 30                          | 15                                           | 6                  | 0                        | 3          | 0              |
| bottle.py 0.12 | 147            | 82          | 10                          | 23                                           | 26                 | 0                        | 6          | 0              |
| Django app     | 71             | 0           | 0                           | 0                                            | 71                 | 0                        | 0          | 0              |
| **All**        | 795            | 545 (69%)   | 55                          | 61                                           | 110                | 4                        | 20 errors, 12 bugs (2.5%) | 0 |

duckproof reports no errors and no warnings on any of the five.

Most of pyright's false alarms come from a few patterns, each repeated many times:
- decorators it cannot see through: toolz's `curry` and `memoize`, peewee's `Node.copy` (about 30), and peewee's `database_required`;
- descriptors: toolz's `instanceproperty`, and bottle's `cached_property` and `DictProperty`;
- types guessed from defaults: a sentinel string, `body=''`, `()`;
- attributes set by metaclasses or mixins, or on function objects;
- `None` that the code has ruled out in ways it does not follow: `hasattr`, context-local stacks, correlated arguments.

The 12 bugs are all real. The ones marked "ran" were reproduced by running them; the rest were read only.

| Bug | Fails when | How duckproof could find it |
| --- | --- | --- |
| bottle: `import cgi` at the top of the module | on Python 3.13, `import bottle` fails (ran) | A module that is missing in the target version. Typeshed's `VERSIONS` file says so. |
| bottle: `_ImportRedirect` has only `find_module` | on 3.12 and later, `bottle.ext.*` imports fail (ran) | Out of reach. |
| bottle: `expires` passes `parse_date(x)` to `utcfromtimestamp` | the `Expires` header is missing or unparseable: `TypeError` (ran) | A project function that returns `None` on some paths, passed to a standard library function. |
| bottle: `ConfigDict.load_dict` reads `key` before the loop binds it | `load_dict([...])` raises `UnboundLocalError` (ran) | A local read before it is assigned, on some path. |
| bottle: `http_date` calls `.utctimetuple()` on a `date` | `response.expires = date.today()`: `AttributeError` (ran) | A method missing on one arm of an `isinstance` union, from stubs. |
| bottle: the reloader's `finally` calls `os.path.exists(None)` | `mkstemp` fails; the real error is hidden | `None` passed to a standard library function. |
| Flask: `get_root_path` passes `mod.__file__` to `abspath` | the package is a namespace package, so `__file__` is `None`: `TypeError` (ran) | `ModuleType.__file__` is `str \| None` in the stubs. |
| Flask: `htmlsafe_dumps` calls `str.replace` on what `dumps` returns | `encoding=` is given, so `dumps` returns bytes: `TypeError` (ran) | A return type that depends on an argument. |
| peewee: `sqlite3.Binary`, `mysql.Binary` when the driver is `None` | a `BlobField` model without a driver installed crashes at class definition (ran, MySQL) | A module bound to `None` on the `ImportError` path. |
| peewee: `_normalize_join` reads `constructor` that no branch set | joining a function alias with `on=`: `UnboundLocalError` (ran) | A local read before it is assigned, on some path. |
| toolz: `NestedCurried.__reduce__` returns `GlobalCurried.NestedCurried` | pickling an instance; the test that would do it is commented out | A misspelled attribute on a `curry` object. |

What this shows:
- duckproof's difference is precision, measured now and not assumed. About 1 in 40 of pyright's errors on this code is a real bug, so a reader has to sort 66 errors to find each one. duckproof reported none of them.
- duckproof still misses real bugs. All 12 bugs pyright found here are ones duckproof missed. Eight of them fall into three kinds that duckproof could report within its two tiers (as an error when the failing path is proven, and as a warning when it rests on stubs):
  - a local read before it is assigned, on some path;
  - `None` reaching a function that cannot take it;
  - a module missing in the target Python version.
- Pyright's own setup moves its count a lot. Run from inside the package, as the mutation runs do, toolz gives 123 errors and not 223, because the tests' `import toolz` does not resolve and the calls in them go unchecked.

### Variables read before they are assigned

`name::unbound` and `name::maybe-unbound`, added for two of the bugs above. Here is what they report on the yardsticks: the four libraries, the Django app, and Django 1.10's own 849 files.

| Project            | Errors | Warnings | Real bugs among them |
| ------------------ | ------ | -------- | -------------------- |
| toolz              | 0      | 0        |                      |
| peewee (repository) | 0     | 2        | 2: `_normalize_join` (the bug pyright found), and `CySqliteDatabase.backup`, which falls through an `if`/`elif` with no `else` for any other kind of destination |
| bottle             | 0      | 1        | 1: `ConfigDict.load_dict` (the bug pyright found) |
| Flask              | 0      | 0        |                      |
| Django app         | 0      | 0        |                      |
| Django 1.10        | 0      | 10       | 0                    |

Django's 10 are of two kinds, which the checker cannot tell apart from the real bugs:
- `if`/`elif` chains with no `else`, where something the code does not show makes sure one branch is taken (a template tag always starts with one of three markers);
- search loops that `break` once they find a value, then use it, where the data makes sure they find one.

pyright reported 27 possibly unbound names on the four libraries, 2 of them real.

Three rules keep the warnings down from 430 on the first run:
- A path out of a `try` part way through, by an exception, is not counted.
- A read under a condition entered after the paths joined is not counted.
- Each way a name may be unbound is kept as its own set of reasons. So a path that is the first time through one loop *and* past another that did not go round counts as the second.

The check costs about 8% on Django (4.2 seconds to 4.5) and 3% on peewee.

### Values that may be `None`

Five of pyright's twelve bugs are `None` reaching something that cannot take it. Each needs
something different:
- bottle's `expires` passes `parse_date(x)` to `datetime.utcfromtimestamp`, and `parse_date`
  returns `None` from its handler. Two things hide it. Where one path gives `None` and another
  gives something not known, the join is `Unknown`, so `parse_date` is said to return `Unknown`.
  And the lambda is inferred where it is defined, 1,000 lines before `parse_date` is bound.
- bottle's reloader passes `None` to `os.path.exists` only if `mkstemp` raises. That is a path
  out of a `try` part way through, which the unbound check does not count either.
- Flask's `mod.__file__` is `str | None` in the stub of `ModuleType`. Instances of the standard
  library's classes are not modelled.
- peewee's two read an attribute of a module bound to `None` when its import fails. Reading an
  attribute of a value that may be `None` is not reported, by choice (see Checks).

A trial kept `None` in such a join (`Unknown | None`), which is what bottle's bug needs. It
warned on bottle's shape in a small file. On the yardsticks it gave 10 new errors (8 on
Django, 1 on toolz, 1 on Flask) and 2 `type::may-fail` warnings, and none was certainly a bug.
In each, other code rules out the `None`: toolz's `num_pos_args` is given `signature_or_spec` of
one of its table's own lambdas, whose signature is always found, and Django's `change_view` unquotes `object_id` only on the
branch where it was given. One is arguable: Django's SQLite backend passes `parse_datetime` of a
stored value to `is_aware`, which fails if the database holds a malformed date. Pyright fares
the same. Of its errors on the four libraries, 169 are about `None` and 5 of those are real.
Of the 49 that pass a value that may be `None` as an argument, 2 are real. The trial was
reverted: a value that is `None` on one path and not known on another is still `Unknown`.

What was kept is the stubs' parameters, followed through what they are declared as. Most are
declared through aliases and protocols (`FloatInt`, `StrPath`, `SupportsIndex`), so a call
was checked only where a parameter was a plain builtin type. Aliases are now followed, across
stubs and to `builtins`. `None` is known not to fit a class, nor a protocol that asks for
something `None` does not have. `time.sleep(None)`, `os.path.exists(None)`, `json.loads(None)`
and `datetime.fromtimestamp("1")` were missed and are now warnings. Nothing changed on the
yardsticks or in the injected mistakes, and the cost is not measurable.

### Objects of the standard library's classes

Of the 30 misspelled attributes read from a local or parameter in toolz, none was caught by
anything: 12 are read from `inspect.Signature` and `inspect.Parameter` objects, 5 from a
string, list or dict, and 1 from a standard library class (`itertools.chain.from_iterable`).
Peewee's are much the same. So calling a class of the standard library now makes an object of
it, a stub's declared return type gives one, and what it has is read from its stub and those of
the classes it inherits from; a string, number, list, dict, set or tuple is read from the stub
of `builtins`. A name it lacks is a warning where it is read, and where it is handed to a
function that needs it (`type::duck-constraint`), unless a declared type for the parameter
says more. `None` passed there is still an error.

Caught by a warning that nothing caught before: 5 more in toolz (123 of 263, counting errors and
warnings) and 2 more in peewee (100 of 294). The `inspect` ones are still missed: most are read
from what `sig.parameters.values()` gives, which needs generic types, and the rest from a
`sigspec` the function is handed where it is not known.

What it costs on the yardsticks:

- toolz gains a warning: `num_pos_args(signature_or_spec(func))`, where `signature_or_spec`
  returns `None` when `inspect.signature` raises. It is the case the trial above judged not a
  bug: toolz only gives it its own lambdas. It is a warning now because the other path is known
  to be an `inspect.Signature`, and a value that may be `None` with a known type was already
  reported that way.
- rich loses a false warning: `None` declared by a stub (`inspect.getdoc`) was not taken out by
  `if docs is None: return`.
- A value a stub declares is taken on trust, so what is worked out from it is a warning; more
  values are now declared. That turned Ansible's two real `type::arity` errors in `virt.py`
  into warnings, through `self.conn` set after a `subprocess` call. Whether arguments fit the
  parameters now rests only on how the function called was found, and they are errors again.
- A comparison is still taken to give a `bool`, though `__eq__` may make anything (peewee's
  `User.name == "x"` builds a query), so the attributes of a `bool` are checked only on `True`
  and `False`: checking every `bool` gave 16 false warnings in peewee's tests.
- Django takes 5.7 seconds, as before.

### Generic classes of the standard library

Most of the `inspect` misspellings were read from what `sig.parameters.values()` gives. So a
generic class's type variables are now followed: a stub's declared type gives an object with
its type arguments (`MappingProxyType[str, Parameter]`), the bases a class names bind those of
the classes it inherits from (`Mapping[_KT_co, _VT_co]`, `Collection[_VT_co]`), and what a
method or property declares is read with them. Looping over an object of a stub class, or
`list()` of one, gives what its `__iter__` declares; indexing one, what its `__getitem__`
declares. Annotations written with a module (`types.MappingProxyType[...]`) are now read.

It caught one more in toolz (124 of 263) and none in peewee (100 of 294). The rest of toolz's
are read through a slice, `params[skip:]`, which is `Unknown` for any list, or from a `sigspec`
the function is handed. What it took to keep the yardsticks quiet:

- A stub that declares a base class means any subclass: `ast.walk` gives `ast.AST`, whose
  `lineno` flask's upgrade script reads. An object a stub declares to be of a class its own
  module has subclasses of is not said to lack anything, until `isinstance` (now followed for
  stub classes, and for `module.Class`) narrows it.
- Two objects of different stub classes in a union were merged into the first, since the
  objects of the previous change: `Comment | DocumentType | Element | ProcessingInstruction`
  showed as `Comment`. So were two functions of the standard library.
- Django's `first_node` loops over `childNodes` and returns a node that is not a comment. That
  one of the four classes lacks `tagName` is not reported where the node is handed on: a union
  a stub declares is reported only when each of its classes lacks the name. Its `None`, when
  the loop finds nothing, is reported, as a warning: Django gains two.
- An element of a tuple a stub declares, unpacked (`for name, p in ....items()`), kept the
  type without the mark of resting on the stub, so `name + 1` was an error. It is a warning.
- Overloads that differ only in their type arguments (`re.match` gives `Match[str]` or
  `Match[bytes]`) agree on the class.
- Django takes 5.6 seconds.

### Swapped arguments

The largest group of mistakes no tool reported: a swapped argument rarely fails in the function
it is passed to, and nothing declares which order is right. But untyped code often names its
values after the parameters they are for, so a call is reported when two of its positional
arguments are each named after the parameter the other is passed as: `has_keywords(sigspec,
func)` for `def has_keywords(func, sigspec)`. An argument counts as named when it is a name or
an attribute (`self.sigspec`). It is a warning, `type::swapped-arguments`: a likely mistake,
not a proven one.

| Swapped arguments injected      | toolz    | peewee   | bottle   | Flask    |
| ------------------------------- | -------- | -------- | -------- | -------- |
| Reported before                 | 2 of 30  | 0 of 30  | 0 of 30  | 2 of 26  |
| Reported by the new warning     | 15       | 13       | 6        | 7        |
| All mistakes, error or warning  | 124 to 139 of 263 | 100 to 113 of 294 | 104 to 110 of 272 | 101 to 108 of 270 |

On the eight yardsticks unchanged it reports nothing, and Django takes 5.6 seconds as before.
What it took:

- A pair that names two ends of one relation is often passed either way on purpose, to undo or
  for the mirror image: `rename(new_model, old_model)` for `def rename(old_model, new_model)`.
  Two names that differ in one word only, where those words are opposites (`old` and `new`,
  `src` and `dst`, `left` and `right`, `a` and `b`, 33 pairs), are left alone. That costs one
  of peewee's: `_normalize_join(dest, src, ...)`.
- Most of the calls are through `self`, to a method of the class being defined, which is not
  known yet while its body is read; and many are of a function the module defines further on.
  These are checked once every class and module is known, against the method as the class (or
  the first base that has it) defines it, whatever replaces it later: bottle's `Bottle` is
  replaced, and its calls were missed until then. A method with a decorator is not taken to
  have its object as `self`; a `classmethod` or `staticmethod` called through `self` is
  checked.
- `self` remembers a method it is asked for, so the second call of `self.add_header` in a
  function, or one in a loop or a comprehension, read a method that was no longer `Unknown`,
  and was not looked at: bottle and peewee each lost one, Flask one.

One predicted is still missed: Flask's `explain_template_loading_attempts`, imported inside the
method from `debughelpers`, which imports `flask.app` and is still being imported when the
method is read. What is left of the swapped arguments is mostly values not named after anything
(`touni(source, 'latin1')`, `start_response(response._status_line, ...)`).

### Nested unpacking

Most of the `None` passed where it is used that no tool reports cannot be proven at the call
(toolz's `getter(None)` returns a function that fails later, `take(None, seq)` is
`islice(seq, None)`, which is allowed). But some can, and were missed for a reason that had
nothing to do with them: peewee's `self._path(None)` loops over `keys`, and was not checked
because its requirements were dropped as resting on a class changed since, `Node`. Nothing had
changed `Node`: one `for i, (name, keys, ...) in enumerate(plan):`, a nested target, was not
modelled, and a statement that is not modelled hands everything it reads, the class it tests
with `isinstance` included, to code that is not followed. From then on `Node` was open, and so
was everything that built a node. Flask had the same in `debughelpers.py`, which tests
`isinstance(..., Blueprint)`: every call through `self` in a `Blueprint` went unchecked.

A nested target is now unpacked through a temporary (`for i, t in ...` with `name, keys = t`
first in the body; for a comprehension, a clause over `[t]`). The yardsticks have 53 such loops,
8 assignments and 5 comprehension clauses: peewee 25, Django 22, rich 13, Ansible 3, Flask 2
and toolz 1.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 139 of 263 (89 errors) | 113 of 294 (67) | 110 of 272 (38) | 108 of 270 (50) |
| After                             | 139 (89) | 123 (77) | 110 (38) | 138 (79) |

Of the 40, 39 are errors at the mistake, wrong calls through `self` (`self.record_once()`
without its function, `self._path(None)`) in classes no longer open, and one a warning in the
loop now checked (`info.apend`, on a list). On the yardsticks it found one hazard,
peewee's `examples/graph.py` (see Known hazards), and once that was fixed it changes nothing:
the same 285 findings, and Django takes 5.5 seconds.

Calls through `self` were also not checked when the method's name was assigned on any object
anywhere: peewee's `Table` sets `self._path`, which hid every call of the JSON helpers' `_path`
method. Only an assignment that may reach the object counts now (see Known hazards, fourth
review, row 3); that alone caught one more in peewee. Before the loop was found, keeping the
requirements a changed class does not touch was tried (`keys` must be iterable whatever `Node`
is): 3 more in peewee, nothing elsewhere. It is not done: once a class changes, all of a body's
requirements are dropped, since which paths it takes may rest on the class too.

### Asserts, chained assignments and loop `else`

The statements left unmodelled most often on the yardsticks were `assert` (3,224, almost all in
tests), `a = b = v` (118) and a loop with an `else` (42). Each handed what it read to code that
is not followed, classes included. toolz's tests read `curry` inside `assert`s
(`assert curry(h)(0.0) == 0`), which left every read through `self` in `curry` unchecked.

`assert test, msg` is now `if test: pass` with `else: raise msg`, so what follows sees the test
hold. `a = b = v` assigns `v` to a temporary, then the temporary to each target. A loop's `else`
runs on the paths that leave the loop without `break`, and the paths that break out join after
it.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 139 of 263 (89 errors) | 123 of 294 (77) | 110 of 272 (38) | 138 of 270 (79) |
| After                             | 155 (94) | 124 (78) | 110 (38) | 138 (79) |

None is lost. In toolz, 9 are misspelled reads through `self` in `curry` and 2 are methods of
`curry` renamed where defined, now warned of. Five more are errors at wrong calls in
`itertoolz.py` (`getter(key)` without its argument), 2 of which were warnings before. peewee's
one is `intersect = __and__ = __compound_select__('INTERSECT')` with its argument dropped.

On the yardsticks it found three hazards, rows 2 to 4 of Found while measuring under Known
hazards. All were in code that was already modelled, but the newly modelled statements made them
show. Once they were fixed, the findings went from 285 to 281:

- Five Ansible warnings are gone. Four were a name read under a later `if`, inside a call
  nested in another call. The fifth is a duplicate: `rpm_key.py`'s `main()` was warned of as
  failing on its `self.json_fail` bug, which is still reported where it is written and at the
  call in `main`. Whether that duplicate is reported depends on which other files are checked
  with it, before this change as well.
- rich has one new warning, at a test now that its `assert` is modelled. It passes
  `1500000.0` where `size` is declared `int`.

Django still takes 5.9 seconds.

### Wrong calls the checker passed over

Of the injected wrong-argument mistakes (a required argument dropped, one too many, a keyword
misspelled), 71 were missed by the last version. Sorted by why, the three biggest causes were:

- A call to a function defined further down the module, or a function calling itself. The name
  is not bound yet where the body is inferred. Such a call is now checked once the module has
  run, against what the name holds then, unless something rebinds it or a `try` around it
  catches `TypeError`. 13 more.
- `exec` or `eval` anywhere in the module made everything it held unknown, even with a namespace
  of its own: bottle's `exec(code, env)` in its template engine. Now only no namespace, or one
  that may be the module's (`globals()`, `vars()`, a `__dict__`), does that. 10 more, in bottle.
- A class whose name is read by a function passed to code that is not followed (a decorator from
  a library, say) was taken to be changed by that code when its statement ran. It may make an
  object and call its methods, which does not change the class: now those methods are taken to
  run at any time, and the class stays known. 10 more.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 155 of 263 (94 errors) | 124 of 294 (78) | 110 of 272 (38) | 138 of 270 (79) |
| After                             | 169 (112) | 135 (87) | 133 (59) | 141 (81) |

None is lost. Of the 51 more, 38 are wrong-argument calls; most of the rest are misspelled
attributes, and 2 are `None` passed where it fails. In toolz, 5 warnings became errors.
The 33 wrong-argument calls still missed are mostly in nested closures (a decorator's inner
function calling `self.method`), methods of a class with a metaclass (peewee's `Model`),
decorated methods, and classes replaced by code that is not followed.

The class-binding fix brought 7 false warnings to peewee's tests, from two hazards that the
class being unknown had hidden: rows 5 and 6 of Found while measuring. Both are fixed, and the
yardsticks stay at 281 findings. Loops that define functions now settle instead of running out of
passes, so Django takes 3.7 seconds, down from 5.7, and Ansible 11.5, down from 12.9.

The next cause was a call through `self` in a function or lambda nested in the method: a
decorator's inner function (`def decorator(f): self.add_app_template_test(f, name=name)`), a
callback (`lambda s: ...` passed to `self.record_once`, itself called wrongly), a thread's
target. `self` there is the method's, and such a call is now checked as one in the method is, as
long as the nested function does not bind `self` itself and the method never binds it to
something else. So is a call through another name for `self` (`me = self`). And bottle's
`functools.wraps(getattr(Bottle, name))` handed `Bottle` to code that is not followed, which
took the class to be changed: every call through `self` in it went unchecked. Reading an
attribute of a class by a name not written out no longer does: what it reads may be used
anywhere, so the class's methods may run at any time, but the class is not changed.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 135 of 294 (87) | 133 of 272 (59) | 141 of 270 (81) |
| After                             | 169 (112) | 137 (89) | 136 (62) | 149 (89) |

All 13 are errors, and none is lost; two are `None` passed where a method of Flask's
`Blueprint` cannot take it. The yardsticks stay at 281. Of the 71 wrong-argument calls first
missed, 24 still are: methods of a class with a metaclass (peewee's `Model`), a decorated
method, an `__init__` that subclasses call through the class (so its `self` may be anything),
calls inside a `del`, and a few that are not mistakes (`func` is a parameter).

Duck constraints now follow another name for a parameter (`q = p; q.x` requires `x` of `p`). It
changes none of the injected mistakes, which never go through a renamed parameter, and none of
the yardsticks' findings.

Of the 120 mutants that pass `None` for a call's first argument, 76 were missed. Sorted by why,
most are not mistakes at the call: the function accepts `None` (`take(None, seq)`, bottle's
`tob(None)` gives `b''`), only stores it for later (peewee's `Asc(None)`, `CommaNodeList(None)`),
or fails inside the standard library (`os.path.join`, `datetime.fromtimestamp`). Of those that
fail at once, two causes were the checker's:

- A call to a function defined further down the module was checked for the number of arguments
  but not for what they are: `total_seconds(None)` in a method of Flask, `html_escape(None)` in
  bottle's error handler. Such a call now keeps what each argument is where the value is known
  (`None`, a number, a string), and that is checked against what the function requires once the
  module has run.
- `in` was not modelled, so `if '(' not in p` required nothing of `p`, and `'(' in None` was not
  reported. Now the right side must be something `in` can look through (`__contains__`, or
  iterable), a string looks only for strings, and a class's own `__contains__` is called.

A call through `self` checked this way had reported, as an error, a requirement that rests only
on a stub: Flask's `self.record_once(None)` hands `None` to `functools.update_wrapper`, which
typeshed declares to take a callable but which accepts `None` at run time. It is now a warning,
as the same call is when checked where it is made.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 137 of 294 (89) | 136 of 272 (62) | 149 of 270 (89) |
| After                             | 169 (112) | 137 (89) | 138 (64) | 150 (78) |

Three more are caught, all errors: bottle's `_re_flatten(None)` and `html_escape(None)`, and
Flask's `total_seconds(None)`. The 11 fewer errors in Flask are the `record_once` calls, now
warnings. The yardsticks stay at 281. What is left among the missed `None` mutants that fail at
once is mostly calls through `self` in classes the checker cannot follow (peewee's `ModelSelect`,
whose bases are changed by code it does not see) and an `assert p is not None`.

Why `ModelSelect`'s bases were taken to be changed: `_HashableSource.__init__` calls
`super(_HashableSource, self).__init__(*args, **kwargs)`. A call with `*` or `**` arguments is not
modelled, so every name it reads was taken to be handed to code that is not followed, the class
named in `super(...)` included. Being handed on, the class may have been changed, so every
attribute of it, and of every class inheriting from it, read as unknown: `__getattribute__`
included, which made each of them look like a class that answers attribute reads itself. Calls
through `self` in all of peewee's query classes went unchecked, and in `AutoField`, which does the
same. The class in `super(C, self)` only says where to start looking for the method, and is no
longer taken to be handed on. Of peewee's 349 calls through `self`, 12 are now left unchecked, down
from 25; 7 of them are in `Model`, which has a metaclass.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 137 of 294 (89) | 138 of 272 (64) | 150 of 270 (78) |
| After                             | 169 (112) | 142 (94) | 138 (64) | 150 (78) |

All 5 are errors, in peewee's query classes: one argument too many (`apply_alias`, `_convert_dq`,
`_get_model`), a misspelled keyword (`_member_sql`), and `None` passed where it fails
(`convert_dict_to_node`). The yardsticks stay at 281.

Calls through `self` in a class a metaclass makes are now checked as warnings. The metaclass may
put something else in the method's place, which cannot be ruled out: peewee's `ModelBase` writes
class attributes under names it computes, through `attrs[k] = ...` and a field's `setattr`. But a
metaclass replacing a method the class body defines is unusual, so a call that method does not
take is likely a mistake. Not when the metaclass's own code writes the method's name as a string
(`namespace["render"] = ...`, row 4 of the fourth review), nor when the class also has `__new__`
or bases that are not listed. Peewee gains 2 warnings, both in `Model` (`self._pk_expr(None)` and
a misspelled keyword to `self.dependencies`); nothing else changes, and the yardsticks stay at 281.

### Misspelled attributes the checker passed over

The misspelled attributes the checker missed most were reads through `self` (24 of 30 in peewee)
and attributes `__init__` sets (25 of 30 in peewee, 15 of 20 in toolz), where the class is
known. Of the 131 such mutants missed in the four projects, 46 were in classes the unset-attribute
check left alone only as meant to be completed by subclasses, because some class they were
related to had a method that raised `NotImplementedError`. In peewee that was nearly every class, through
`Node.__sql__`; in bottle, every template class through `BaseTemplate.prepare`; in Flask,
`SecureCookieSessionInterface` through `SessionInterface.open_session`. But those classes write
the method themselves, so an object of one is complete as it is. Now a class is left alone only
when an object of it, or of a subclass in the project, finds such a method through its MRO, and
not when that method replaces one a base writes, which says the class does not support it
(peewee's `Insert.where`).

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 144 of 294 (94) | 138 of 272 (64) | 150 of 270 (78) |
| After                             | 169 (112) | 166 (94) | 145 (64) | 155 (78) |

None is lost, and all 34 are warnings: 32 of those 46, and two methods renamed where they are
defined in Flask, found where `self` reads them. The yardsticks stay at 281: no class the change brings into the
check reads an attribute nothing sets.

Of the misses left, 31 are in classes that are checked: an attribute set on two paths of
`__init__` with only one misspelled (toolz's `curry._partial`), one every object has anyway
(`__doc__`, `__name__`), or one nothing reads through `self`. Most of the rest are in classes
with a base outside the project (Flask's `Request`, from werkzeug), or with `__getattr__`.

### Renamed functions the checker passed over

Of the 75 functions renamed where they are defined that went uncaught, 33 break nothing in the
project: nothing calls them (13), they override a method the base still has (11), their class
is built on one from outside (6), or they are only named in strings or are a property's setter.
Of the rest, 14 were read by their bare name, which should have been an undefined name or an
import of a name the module does not define. Neither was reported, for one reason: the checks
were off. One `exec` or `eval` anywhere in a file, or one read of `sys.modules`, turned off
undefined names in the whole file: in bottle, both, so nothing read that nothing binds was ever
reported there. And one read of `sys.modules` anywhere in the project turned off imports of
names a project module does not define, in every file: Flask's `cli.py` reads
`sys.modules[module]`.

Now `exec` and `eval` turn the check off only without a namespace of their own (bottle runs
templates with `eval(code, env)`), and not on a path only Python 2 takes, when checking for
Python 3 (bottle's `eval(compile('def _raise...'))`). Reaching into `sys.modules` makes them
warnings: a module can be given names through it, but rarely is. `sys.modules[__name__]`, a
module reaching itself, still turns the check off. An import hook can make up a submodule of
any package (Flask's `flask.ext` finds `flask.ext.foo` as `flask_foo`), so with a file that
reaches `sys.meta_path` or `sys.path_hooks`, an import from a package of the project is not
reported.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask |
| --------------------------------- | ----- | ------ | ------ | ----- |
| Before                            | 169 of 263 (112 errors) | 166 of 294 (94) | 145 of 272 (64) | 155 of 270 (78) |
| After                             | 169 (112) | 166 (94) | 152 (64) | 162 (78) |

None is lost, and all 14 are warnings, since both projects reach into `sys.modules`. Two in
Flask are functions nothing calls but `flask/__init__.py` imports (`render_template_string`,
`get_template_attribute`). The yardsticks stay at 281. Without the import hook rule, Flask's
gained 5 warnings: 4 imports from `flask.ext`, which its hook provides, and one real
`from flask import Module` in a test application, which this Flask no longer has. The rule
silences that one too.

### Checked with the tests beside it

The mutants above are checked with the changed file alone. A project is checked whole in real
use, its tests included, and peewee checked that way caught fewer: 138 of 294, against 166 with
`peewee.py` alone. Two causes, both in how a class handed to code that is not followed was
treated:

- A test handing a class to such code (`loader(SqliteQueueDatabase)`, or
  `MySQLDatabase.__new__(MySQLDatabase)`) took it to be replaced: every attribute of it and of
  every class it inherits from read as unknown, and every call through `self` in `Database` went
  unchecked. Now such a class is only handed on. What its methods are is still taken as written
  in the class, and a call through `self` that they do not take is a warning that says the class
  was handed on. A class made by `type(name, bases, namespace)` still has its bases taken to be
  replaced, since the namespace may put anything in them.
- A class made after one of its bases was handed on looked up `__getattribute__` and `__new__`
  through that base, found them unknown, and so was taken to answer attribute reads itself and
  to be made in a way that is not known. Each class in the family hid the calls of every other.
  peewee's tests define `ReconnectMySQLDatabase(ReconnectMixin, MySQLDatabase)` after another
  test hands `MySQLDatabase` on. Hooks are now looked up as written.

| peewee mutants caught, error or warning | `peewee.py` alone | With the tests |
| --------------------------------------- | ----------------- | -------------- |
| Before                                  | 166 of 294 (94 errors) | 138 |
| After                                   | 166 (94)          | 162 (66)       |

None is lost either way, and the yardsticks stay at 281. With the tests, 26 of the file-alone
errors are warnings, in classes the tests hand on (`Database`'s `self._log_query(sql)`, for
one). 5 mutants are still caught only with the file alone.

### What neither duckproof nor pyright catches

The same 294 peewee mutants, checked by pyright on `peewee.py`: both catch 145, pyright alone 36,
duckproof alone 21, and neither 92. Of those 92, 68 make peewee's own tests fail:

| Mistake                              | n  | What catching it would need |
| ------------------------------------ | -- | --------------------------- |
| Misspelled attribute read, not `self` | 16 | knowing the receiver: parameters such as `ctx` and `model` take whatever is passed, mostly from code outside the file |
| Function renamed where defined       | 16 | nothing, for 10: they override a method a base still has, so callers quietly get the base's. The rest are called only from the tests, or through receivers not known |
| `None` passed for the first argument | 13 | following the value into what is stored: most are kept in an object (`Asc(None)`, `QueryEvent(None, ...)`) and fail later, in another method |
| First two arguments swapped          | 13 | values of different kinds at the call; most are both strings, both nodes, or both unknown |
| Misspelled where `__init__` sets it  | 8  | a warning for an attribute that is set and read nowhere: 6 are private (`self._coerce_x = False`) |
| Misspelled attribute read of `self`  | 2  | knowing the class: both are in `ForeignKeyField`, reached through a descriptor |

A private attribute set through `self` and read nowhere in the project, close to one that is
read, was the cheapest of these, and is now a warning (`type::unread-attribute`). Measured by a
prototype on the yardsticks before it was written, without the closeness it fires 8 times (2 in
rich, 6 in Django), each a reference kept on purpose (`self._base_geom = geom`); with it, none.
The yardsticks stay at 281, Ansible's Python 2 included. A class with `__getattr__` is checked
too: it answers only for what is missing, and in peewee's `Function` it hides the mistake,
answering for `_coerce` when the misspelled assignment left it unset.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask | peewee with its tests |
| --------------------------------- | ----- | ------ | ------ | ----- | --------------------- |
| Before                            | 169 of 263 (112 errors) | 166 of 294 (94) | 152 of 272 (64) | 162 of 270 (78) | 162 (66) |
| After                             | 173 (112) | 177 (94) | 153 (64) | 165 (78) | 173 (66) |

All 30 are warnings, and none is lost. Every one is an attribute misspelled where `__init__` sets
it, among them the 6 private ones of peewee's 68 that neither checker caught.

### Arguments carried into what is called

The rest of the 68 need what a caller passes to reach the body it calls. duckproof already runs a
body with the arguments of each call it can follow, so the question was why peewee's values never
got there. Its objects were unknown from the moment they were made: `Table("users")`,
`ValuesList(...)` and `Select()` all were, wherever they were made. Each of these left the object
being made unknown, and each is now followed:

- **`*args` and `**kwargs` handed on whole.** A call with `*` or `**` was not modelled, so in
  `super(C, self).__init__(*args, **kwargs)` the object escaped to code not followed. A function
  that uses its `*args` and `**kwargs` only to hand them on whole now hands on what it was given,
  when it runs for a call that is followed: the call is followed as if they were written out.
  Decorators' wrappers are the other common case (`def wrapper(*args, **kwargs): return
  func(*args, **kwargs)`). Handed to anything but the project's own function, method or class,
  the call is not modelled, as before, unless nothing is handed on. A tuple, list or dict
  written out and unpacked (`f(*(a, b), **{"k": v})`) is its items written out.
- **`super().__init__()` reaching `object`'s**, which does nothing: it was a call of something
  unknown, handed the object. Only with no arguments, and when every class the object's is made
  of is the project's.
- **`setattr(self, "name", value)`**, with the name written out: it is `self.name = value`.
- **A `__dunder__` that only describes the object** (`self.__name__ = name`, in peewee's
  `Table`): stored like any other attribute, where `__class__` and `__dict__` still make the
  object unknown.
- **`functools.wraps(wrapped)(wrapper)`**, as a decorator in a decorator: `wrapper` itself.

Following more brought out one warning that is not a mistake. `Database.__init__` calls
`self.init(database, **kwargs)`, which closes the connection if it is open and only then sets
`self.deferred`, which `close` reads. Whether it is open is not known (`_state` is a
`threading.local`), so the call was said to fail on some path. A missing attribute that a method
of the object's class sets is now left out of what may fail on some path: it says when methods
run, not that the name is wrong. It is still an error on a path certain to be taken.

| Mistakes caught, error or warning | toolz | peewee | bottle | Flask | peewee with its tests |
| --------------------------------- | ----- | ------ | ------ | ----- | --------------------- |
| Before                            | 173 of 263 (112 errors) | 177 of 294 (94) | 153 of 272 (64) | 165 of 270 (78) | 173 (66) |
| After                             | 174 (113) | 177 (96) | 153 (64) | 165 (78) | 173 (68) |

The yardsticks stay at 281. One more is caught, in toolz, and three warnings are now errors, two
in peewee and one in toolz: what was found through a constructor is now proven. One toolz error
is a warning: with more of toolz
known, its test `test_introspect_builtin_modules` is seen to hand every class in `toolz.functoolz`
to code that is not followed (`vars(mod)`), `curry` among them. peewee takes 4.0 seconds, from
3.1, following calls that it did not before; Django, Ansible and rich take no longer.

So the values now reach far more of the project, but none of the 68 is caught by it yet. In
peewee's tests, what is made reaches the code the mistakes are in through `self` of a
`unittest.TestCase` subclass (`self.assertSQL(query, ...)`), and `self` there is unknown, the
class being built on one from outside the project. That is next.

### Tests run as unittest runs them

Once a module is imported, unittest makes an object of each class in it built on
`unittest.TestCase` for each of its test methods (those whose name begins with `test`), runs
`setUp` on it, then the method. The checker now does the same once a module has run: each test
from the state the module left, on a new object of the class whose attributes from
`TestCase.__init__` are not known, within one module statement's budget for the file's tests
together. So `self.assertSQL(query, ...)` is followed with the query the test made, as a call
in the project's own code is. A test run through a decorator (peewee's `@requires_models`)
runs through what the decorator made; one skipped by `unittest.skip` or made an expected
failure is not run, since the stub does not say what the decorator gives.

What fails is reported at the test's `def` (or at the class, for a test it inherits from
another file): `type::failing-call` if it fails on every path, `type::may-fail` if on some.
`with self.assertRaises(...)` is unittest's own context manager, which may swallow what is
raised, so a test that expects the failure is not reported. Nor is a failure the file already
reports, at its own line or as what a call there fails by: a test calling a function the
definition already showed fails adds nothing. What the tests do to the project's classes and
functions (patching one, handing one to code not followed) is undone once they have run: it
happens only when the tests run, and the rest of the project is checked as if they had not.
The first version left it, and lost a warning in peewee itself.

The ground truth checks this too: `tests/ground_truth.py` runs each fixture's `TestCase`
classes with unittest, and an error the checker reports at a test that passes is a false
error. Both in `unittest_runs.py` are seen to fail.

| Mutants of peewee, checked with its tests | Caught, error or warning | Errors |
| ----------------------------------------- | ------------------------ | ------ |
| Before                                    | 173 of 294               | 68     |
| After                                     | 173                      | 68     |

The yardsticks stay at 281: none of the projects' own tests is reported failing. peewee
takes 5.1 to 5.8 seconds, from 4.0; the others take no longer. Three mutants already caught
are now also reported at a test that reaches them; none of the 68 is caught.

That is because what the tests make is still not known by the time they hand it on. peewee's
query methods (`from_`, `where`, `join`, 69 in all) are wrapped by `@Node.copy`, which calls
`self.clone()`: `obj = self.__class__.__new__(self.__class__)`, then
`obj.__dict__ = self.__dict__.copy()`. Neither is followed, so `users.update(...).from_(vl)`
is unknown, in a test or anywhere else. Following a copy made that way is next.

### Objects copied through `__dict__`

peewee copies a query before each of its methods changes it (`@Node.copy`), with
`obj = self.__class__.__new__(self.__class__)` and then `obj.__dict__ = self.__dict__.copy()`.
Neither was followed, so a query built by chaining (`users.update(...).from_(...)`) was unknown.
Both now are:

- **`cls.__new__(cls)`**, for a class of the project with no `__new__` of its own or inherited,
  and no base outside the project or metaclass: `object.__new__`, which makes an object of the
  class with nothing set on it.
- **`obj.__dict__ = src.__dict__.copy()`**, or `dict(src.__dict__)`: `obj` has what `src` has
  set on it, the same values under the same names. Only for two variables that each hold one
  object, of classes that keep what is set on them in `__dict__`: not one with `__slots__`,
  `__setattr__`, `__getattribute__`, or a base outside the project.

Following the copy into peewee's `Context`, which renders a query, turned up four more things
that made an object unknown for no good reason. Each is now followed:

- **`del mapping[key]`** was a statement the checker did not model, and what the function
  returned was then unknown (`Context.__call__` deletes from its `**overrides`). It runs
  `__delitem__` on an object, and leaves a list or dict holding what its type says.
- **A call with unpacking that is not known** (`self.state(**overrides)`, where `overrides` is
  used for more than handing on) was an expression not modelled, which hands every name it
  reads to code that is not followed: `self` too. It is now a call of code that is not
  followed: what is handed to it may change, and a method's object with it, but nothing
  else.
- **A value set on the object itself, called** (`self.state()` where `__init__` set
  `self.state`), is not handed the object, as a method of its class is. Nor can it already hold
  it: code that had the object would have made it unknown. So the object is kept.
- **Arguments handed on to an object with a `__call__`** (`self(scope=scope, **kwargs)` in
  peewee's `scope_values`) are followed into `__call__`, as they are into a function.

| Mutants, caught (errors) | toolz     | peewee    | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | --------- | -------- | -------- | --------------------- |
| Before                   | 174 (113) | 177 (96)  | 153 (64) | 165 (78) | 173 (68)              |
| After                    | 177 (114) | 178 (97)  | 156 (66) | 165 (78) | 177 (73)              |

The 281 yardstick findings stay, and Ansible gains one warning: in `ec2_asg.py`,
`module.exit_json(changed=changed, **asg_properties)` was an expression not modelled, whose
names were not looked at. `asg_properties` is assigned only when the state is `present` or
instances are replaced; it is read when the state is `absent` too, after `exit_json`, which
does not return, though the checker cannot see that. A warning, as `name::maybe-unbound` is.
The times are as before.

None of the 68 is caught yet. The four mutants of peewee newly caught with its tests are ones
pyright catches too. A rendered query is still unknown, one layer down: the keys of an
`Update` are columns found by `getattr(table, name)` with a name from `**kwargs`, or through
`table.c`, a descriptor whose `__getattr__` makes them. An item whose key is unknown hands the
`Context` to code that is not followed (`item[0].get_sort_key(ctx)`), and the rest of the
query renders against an unknown context. Reading an attribute by a name that is not known is
next.

### Attributes answered by the project's own code

peewee makes every column through code that answers an attribute read: `table.c` is a
descriptor (`_DynamicColumn.__get__`) giving a `ColumnFactory`, whose `__getattr__` makes a
`Column` for any name. Such a hook ran unseen, and the object it was read from, with all it
held, was forgotten. Now, where the class and the hook are the project's (no `__getattribute__`,
no base outside the project, nothing changed unseen):

- **`__getattr__`** is followed with the name, when neither the object nor its classes have
  it, and `obj.name` is what it returns.
- **`__get__`** of a descriptor the class holds (an object of a class of the project's with a
  `__get__`) is followed with the object and its class. What the object has itself comes
  first, unless the descriptor also has `__set__` or `__delete__`.
- **`getattr(obj, name)`**, where `name` holds one of a few known strings, reads each, through
  these hooks too. And a `**kwargs` a followed call makes is keyed by the names the keywords
  were given under, so `for key, value in kwargs.items(): getattr(table, key)` reads the
  column that keyword names.
- **`__hash__` and `__eq__`**, and the other methods Python may call on its own (putting an
  object in a set, a key in a dict, formatting it), are followed with the other operand not
  known. One that changes nothing that existed before it ran (peewee's `__hash__` returns what
  the object holds; its `__eq__` makes an expression) leaves the object as it was, however
  often it runs. One that changes something still runs unseen and the object is forgotten: the
  ground truth caught a first version that took such a change to happen for certain.
- **A comparison method of the project's** gives what it returns (`users.c.id == 1` is an
  `Expression`), not only a `bool`.

Three things found on the way were wrong rather than imprecise, and are fixed:

- **A comparison with something not known was a `bool`.** Its class may have a comparison
  method that gives anything (a column, an array); it is now not known. So is `==` on an
  object whose `__eq__` is not followed. Signatures that returned such a comparison
  (`(n: Protocol[__lt__]) -> bool`) now return `Unknown`.
- **The free names of a function included the parameters of functions nested in it.** Running
  peewee's `_e` (a factory in a class body whose `inner(self, rhs)` it returns) unseen handed
  on whatever `self` was where it ran: inside a followed `__hash__`, the column itself. A nested
  function now adds only its own free names.
- **`hash((a, b))`** used what it holds as if formatting it, running `__add__` among others;
  it now hashes it.

And a dict key assigned is added, not replaced: assigning `d[k]` never takes a key away, so
`d` keeps holding every kind of key it held.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (73)              |
| After                    | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (74)              |

The yardsticks are unchanged, at 282 with the Ansible warning of the last section, and the
ground truth agrees on all 152 fixtures. peewee takes 5.9 seconds, from 5.4; the others take
no longer. One mutant (`CTE._recursive` misspelled) is now an error rather than a warning.

None of the 68 is caught yet. Columns and expressions are now known, and a dict filled with
them outside a loop is too; but objects made inside a loop and kept in a list or dict (the
columns of an `UPDATE`, as `_merge_column_kwargs` makes them) are forgotten where the loop's
passes are joined: `for i in [1, 2]: d[K()] = 1` leaves `dict[Unknown, ...]`. Rendering a
query goes through such loops at every turn. Keeping what a loop makes, as one object that
stands for any of them, is next.

### What a loop makes, and what goes through builtins

The last section ended on objects made inside a loop and kept in a dict, as
`_merge_column_kwargs` makes the columns of an `UPDATE`. They were forgotten where the loop's
passes were joined: the dict's new type named one object that stands for all of them, and the
objects it had named were taken to be lost. An object folded into one that stands for any of
its kind is now still named, so `for name in names: d[Column(name)] = name` gives
`dict[Column, str]`.

Following the query further down, to where it is rendered, found six more places where a
known object was forgotten, each general rather than peewee's own:

- **Builtins that go through an object** (`list`, `tuple`, `sorted`, `min`, `max`, `set`)
  forgot it. They now call its `__iter__` and the `__next__` of what that returns, or its
  `__getitem__`, as a loop does; `next(o)` calls `__next__`. One that certainly cannot be gone
  through is an error, as for a loop, and nothing after it runs.
- **`__iter__ = None`**, Python's way of saying an object is not iterable (peewee's columns
  set it, since they have `__getitem__`), was taken to make it iterable.
- **`sorted(items, key=ctx.column_sort_key)`**, a method of an object as the key, was not
  followed, and neither the object nor the items were known after. It is followed; a key that
  is not followed now forgets the object it is a method of, as it should have.
- **`isinstance(obj, types.GeneratorType)`**, with a class of `types`, was not decided for an
  object of the project's; it is false when the object's class is built only from the
  project's. peewee's `Expression.__init__` asks it of every right-hand side.
- **A closure run unseen** forgot every variable of the call that made it. peewee's operator
  methods are closures (`__lt__ = _e(OP.LT)`, `__radd__ = _e(OP.ADD, inv=True)`); once any
  class built on `ColumnBase` reached code that is not followed, each stood for all of them,
  and `c < 1` built both `Expression(c, ...)` and `Expression(1, ...)`. A closure may change
  the objects it reaches, and rebind what it, or a function in it, declares `nonlocal`; what it
  only reads (`inv`) is now as it was.
- **`d[key]`** with an object as key asked the key for an index, as for a list, and forgot it.
  A dict hashes it instead.

And two that were not modelled at all:

- **`%`** was syntax the checker did not model, so every `"t%d" % n` forgot what it read. It
  is now an operator: the remainder of numbers (with the sign of the divisor, and modulo by
  `0` an error), a string formatted with values, which runs what shows each value, and
  otherwise `__mod__` or `__rmod__`. A string formats the values itself: an object's
  `__rmod__` answers only if it may be a string of a class of its own. `x %= n` is modelled too.
- **`x = f()`** where `f` never returns did not end the path, as `f()` alone does: the
  variable held `Never`, and joined with the other branch, became not known.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (74)              |
| After                    | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (74)              |

The yardsticks are unchanged at 282, the ground truth agrees on all 154 fixtures
(`objects_through_builtins.py` and `closures_kept_apart.py` are new), and no project takes
longer. With its tests, two peewee mutants already caught are found in more places, and one in fewer.

None of the 68 is caught yet. An `UPDATE` query, its columns, the dict of what it sets, the
sorted items and the alias manager are now known down to where peewee renders a column inside
`with ctx.scope_column():`. There, `Context.__call__(**overrides)` hands the keywords it was
given on to `self.state(**overrides)` after reading and deleting from them, which is a call
whose unpacked keywords are not known: the state, and so `ctx.scope`, is not known, and every
`if ctx.scope == SCOPE_...` in rendering is undecided. Following a `**` dict of known keys,
each of which may or may not be there, is next.

### Arguments unpacked from what the checker holds

Rendering peewee's `UPDATE` stopped at `Context.__call__(**overrides)`, which reads and
deletes from the keywords it was given and hands the rest on with `self.state(**overrides)`.
Unpacking anything but what was written out, or the `*args` and `**kwargs` the function was
handed whole, made the call one whose arguments are not known: the state, and so
`ctx.scope`, was not known, and every `if ctx.scope == SCOPE_...` in rendering went both ways.

- **`f(**options)`**, last, where nothing else passed runs code (each is a name or a
  constant), and `options` (or `obj.attr`, held by the object itself) holds a dict whose key
  is a known string: that keyword may be passed. A parameter with a default is then the value
  or the default; one without is the value, since where the key is not there the call raises.
  A key that is certainly not there is not passed, so `needs(**{"b": 1})` is missing `a`, an
  error. Into `**kwargs` it goes as a keyword that may be there, and so it stays when handed on.
- **`f(*items)`**, last of the positional arguments, likewise, where `items` holds a tuple of
  known length (or tuples of one length): its items are passed in order. peewee's
  `Entity(*self._path)`.

A dict with two known keys has `str` for its key, as any two strings of one union do, so it is
unpacked as before; peewee's `scope_values(subquery=True)` hands on such a dict.

Four more things found on the way:

- **A method `None` lacks** (`self._update.items()`, where `_update` is a dict or `None`):
  where the object is `None` the call raises, and the path goes on only with the rest. It was
  not known.
- **A method called with `*args`** for a call the language makes (`__exit__(self, *exc)`)
  was not followed, and the object was forgotten.
- **An object made on a later pass of a loop** was taken to be one of those made before it:
  setting what it holds rewrote the object standing for those, and forgot all they held.
  `for k, v in items: out.append(NodeList((k, SQL("="), v)))` forgot every column in `items`.
  An object is now one of those an object standing for several was made from only if it was
  folded into it; one standing for any of its kind (a value from outside) still may be any.
- **The per-call budget** of 10,000 statements is spent before a column is rendered inside a
  followed call (about 15,000 are needed), and rendering a whole query needs more. It is left
  as it is: raising it to 100,000 made peewee take 9.9 seconds rather than 5.9.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 177 (74)              |
| After                    | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 178 (74)              |

With its tests, one more mutant is caught, as warnings: `Field.bind` reading
`self.column_name` misspelled (`TextField` has no attribute `column_name_x`). It is not one of
the 68. The yardsticks are
unchanged at 282, the ground truth agrees on all 155 fixtures (`unpacked_arguments.py` is
new), and no project takes longer.

None of the 68 is caught yet. An `UPDATE` is now known through its loop over the columns and
into rendering; what is left is the budget, and a dict of two keyword names, which the type of
a dict cannot keep apart.

### What stopped the render, and what following it costs

Followed with a budget of 2,000,000 to see past the budget, rendering peewee's `UPDATE ...
FROM` came back `Unknown` at each of these in turn. Each is fixed:

- **`isinstance` on one of several objects.** `NodeList.__sql__` renders `nodes[i]`, `i` from
  `range`: one of the tuple's nodes, not known which. `isinstance(obj, (Node, Context))` was not
  decided, so `Context.sql` also wrapped the node in `Value(obj)`. It is decided now when the
  answer is the same for each object, and none was taken on trust from an annotation;
  `inspect.isclass` likewise. `range(...)` of numbers gives numbers (a list of them on
  Python 2), not `Unknown`.
- **A dict of two keyword names.** `scope_values(subquery=True)` hands `Context.__call__`
  `scope` and `subquery`, which widened to `str`: the state handed on was not known. The keys
  of a dict `**kwargs` makes are now named, up to eight, and stay named when two paths' dicts
  of named keys join. `get` of a key none of them is gives the default.
- **The state popped off the stack.** `self.state = self.stack.pop()` in `__exit__` made the
  stack's elements `Unknown`, and so forgot the popped `State`. What is left after a removal is
  now of the one kind there was, if anything is; of several kinds it is still `Unknown`, since
  a whole kind may be gone. That a collection may be empty after a removal is not in its type,
  so what a list, set or dict's elements lack, where it is handed to code that uses them, is now
  a warning ("it may hold none"), except for one written out there with an element. That also
  stops an error that was not proven: a list appended to on one path only.
- **Recursion that goes nowhere.** Once something was `Unknown`, `Value.__init__` looped over
  its unknown value and made `Value(item)` for each, with the same unknown, at every level up
  to the re-entry limit, and two branches doubled it at each: 8,747 constructor calls in one
  render. A call handed just what a run of that function still in progress was is not followed
  now, as one past the re-entry limit is not. That is what made ansible take 1.9 seconds rather
  than 4.8.
- **Depth.** `Context.sql` is six calls of itself deep in this render. Calls are now followed
  32 deep (from 16), a function inside itself eight times (from three). An unoptimized build
  needs more stack for that: test threads get the CLI's 512 MB (`.cargo/config.toml`).

With all of that, the render reaches `ctx.scope_sourcx` and the mutant is an error, given about
200,000 of budget: some 1,700 calls at 100 each. A call gets 10,000, and that is where it is
left, for these reasons:

- At 300,000, peewee took 7.9 seconds rather than 5.4, and rich 2.1 rather than 0.7. Worse, a
  file's tests share 2,000,000 between them, so a few tests that use all of theirs leave the
  rest of the file unrun: `tests/dataset.py` stopped catching a misspelled `column_name` it
  catches now.
- Charging less for a call (10 or 5 rather than 100, with a budget of 30,000 or 20,000) fits
  the render too, but made peewee slower still (12 seconds): code that runs out of budget then
  makes many more calls before it does, and following a call is not cheap in a large program
  state.
- Through the tests it would take much more: the `UPDATE ... FROM` test is one of 224 in
  `tests/sql.py`, which would need some 45,000,000 between them.

So what stands between the 68 and being caught is now the cost of following a call: making
that cheaper (what is copied and joined back for each) is next.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (114) | 178 (97) | 156 (66) | 165 (78) | 178 (74)              |
| After                    | 177 (115) | 178 (97) | 156 (66) | 166 (78) | 178 (74)              |

toolz's `self._should_curry(args, kwargs, exc)` with an argument too many is now an error
rather than a warning, and Flask has one more mutant caught, as a warning. The yardsticks gain
one finding, a real mistake: ansible's `rpm_key.py` calls `self.json_fail(...)`, which
`RpmKey` does not have (it means `self.module.fail_json`), now reported as a warning. The
ground truth agrees on all 156 fixtures (`rendering_followed.py` is new), and Python reaches
573 of 629 revealed types and 114 of 152 errors (from 568 of 624 and 113 of 151). Every
project is as fast or faster: Django 2.8 seconds (from 3.2), ansible 2.0 (4.8), peewee 5.4
(6.2), rich 0.7.

The mutant runs now run in parallel, each worker on its own copy of the project, with the same
results row for row: every project alone in 45 seconds, and peewee with its tests in 10
minutes rather than 39.

### What stops the 68

Each of the 68 was put to peewee's own tests to find one it breaks, and then checked with only
that test run and every budget raised a hundredfold (a call 2,000,000, a file's tests
20,000,000): what is still missed then is not for want of budget.

| What happens to the mutant                                  | n  |
| ----------------------------------------------------------- | -- |
| No test breaks any more (peewee's tests have changed)       | 7  |
| Caught already, with the file alone (`type::unread-attribute`) | 5  |
| Missed, in a test of models (`ModelTestCase`)               | 48 |
| Missed, in a test of SQL from tables, or of the database    | 8  |

None is caught by the budget alone. 48 of the 56 left are reached only through models, whose
classes peewee's metaclass `ModelBase` makes: `SalesPerson._meta` and `SalesPerson.first`, set
by it, are `Unknown`, and so is every query built from them. Running a project's metaclass when a
class is made is what most of the 68 wait on. Of the other 8: a renamed override whose base
still has the method (`Ordering.collate`, `ColumnBase.collate`), which raises nothing; `fn`,
whose functions `__getattr__` makes; a table's columns, set with `setattr` in a loop over the
names it is given (`Person.id`); and the `sqlite3` connection under the database tests.

One blocker on the way was general, and is fixed: `getattr(object, "name", default)` handed the
object to code not followed, which forgot it and all it held. peewee's `WrappedNode` asks a
column so for `_coerce`, so every `desc()`, alias and negation forgot the column's table, and
every query on that table after it was `Unknown`. It is now what `object.name` reads if the object
has it, the default if it certainly does not, and either when that is not known
(`getattr_with_default.py`). Flask's `_get_data(None, cache)` mutant, which reads `None.data`
past such a `getattr`, is now an error rather than a warning.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | peewee with its tests |
| ------------------------ | --------- | -------- | -------- | -------- | --------------------- |
| Before                   | 177 (115) | 178 (97) | 156 (66) | 166 (78) | 178 (74)              |
| After                    | 177 (115) | 178 (97) | 156 (66) | 166 (79) | 178 (74)              |

The mutation runs are now in `scripts/mutation/` (`rounds.sh`, see Does it catch mistakes?),
with the list of the 68 in `peewee-68.txt`.

#### Following the project's metaclass

A metaclass of the project whose only base from outside it is `type` is now followed where the
class statement calls it (`metaclass_made.py`): its `__new__`, with `type.__new__` and
`super(M, cls).__new__` giving the class being made, and its `__init__`. For this, what a class
holds became part of the program state (`class_state.py`): an object a class body stores is one
object, followed whichever way it is reached, and a class given an attribute at module level or
in a call being followed holds it on that path. A metaclass that sets attributes under names it
works out (`setattr(cls, name, accessor)`, as peewee's fields do) may have replaced any of them:
a value the body wrote is then `Unknown`, a method is taken as written, and what is found
through the class is a warning. Where the metaclass is not followed (too deep, a base from
outside), the class is what a class a metaclass makes always was: not known.

peewee's `ModelBase.__new__` needed more along the way, each general: `isinstance` of a class
against its metaclass, and against a class of the project that is not one; `any(test(b) for b in
bases)` over a tuple; `getattr(meta, "database", None)` with a class or `None`; `hasattr` of a
class, and of several values that agree; `dict.pop` of a key the dict cannot hold; a class's
`__dict__`, and an object's where it is only read; `setattr(self, key, value)` on an object, which
no longer hands it to code not followed; `del self.table`, which calls the property's deleter;
`f(**options)` with keys not known, followed with each parameter given what may be one;
`sorted` of nothing; and a loop over nothing at all. And one for speed: a function released to
code not followed is not run unseen again, which it already may be at any time. Without it,
peewee's tests took ten times as long.

`Model` and a model made from it directly now have what the metaclass gives them:
`Base._meta` is the `Metadata` it made, with its database. A model made from one of those
(`class User(TestModel)`) does not: the options it inherits go through a dict whose keys come
from the base's `Metadata.__dict__`, and a dict is tracked by the join of its keys and of its
values, so which option is which is lost, the class `Meta(cls, **options)` names is not known,
and the model is handed to code not followed. Tracking a dict's values key by key is what that
waits on, and peewee's tests make nearly every model that way. None of the 68 is caught yet.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | the 68  |
| ------------------------ | --------- | -------- | -------- | -------- | ------- |
| Before                   | 177 (115) | 178 (97) | 156 (66) | 166 (78) | 7 (1)   |
| After                    | 178 (115) | 178 (99) | 156 (66) | 168 (79) | 7 (3)   |

The yardsticks report the same as before. peewee, with its tests, takes 7.6 seconds, from 5.9.

#### Dicts key by key

A model that inherits from another model (`class User(TestModel)`) gets its options from the
base model's `_meta.__dict__`, in a loop over its keys. A dict was a join of its keys and a
join of its values, so that loop lost which option was which. Now:

- **A dict whose keys are all strings written out is followed key by key**: what each key
  holds, and whether it is certainly there. That covers a dict display, `{}`, `dict()`, a
  class's or object's `__dict__`, a metaclass's namespace and a call's `**kwargs`. Reading,
  `get`, `pop`, `setdefault`, `update`, `copy`, `clear`, `del` and `in` use it. Something put
  in under a key that is not known gives it up, and the dict is a join again.
- **`f(**d)`** passes the keys `d` certainly holds, and may pass those it may hold.
- **A `for` loop over such a dict, or one of its views, runs the body once for each key**, in
  order, with the loop variable that key. A key that may not be there is an iteration that
  may not happen. What it reports in more than one iteration is reported once.
- **`setattr(obj, name, value)` with a name that is known after all** (a parameter given one,
  a key gone through one by one) is `obj.name = value`. With one of a few names, each is the
  one on a path of its own.
- **A metaclass that changes the namespace** before `type.__new__` gives the class what the
  namespace holds. A name it took out (`attrs.pop("Meta")`) is not on the class.
- **`copy.copy` and `copy.deepcopy`** of an object of the project's, or a list, set or dict,
  give a new one holding what the original does (or copies of it). A class that says how it
  is copied, or reads attributes through `__getattr__`, is not followed.
- `str.startswith` and `str.endswith` on strings written out are known.
- The metaclass's `__new__` gets 100,000 statements to make a class, not 10,000: it runs once
  for each class and goes through the class's and its bases' options one by one.

Two bugs came up on the way. A loop over a view of an empty dict ran its body once: the view
was taken for something else. And a loop that did not settle while a function definition was
checked forgets every variable, which then counted as the function changing every variable of
its module. When that function was later run unseen, peewee's `multi_types` was forgotten, and
`Value(0.75, False)` came out as perhaps going through a float. Now such a function changes
only what it declares `global` or `nonlocal`.

The mutant counts are as they were (the 68: 7 caught, 3 as errors). A model whose base is
itself a model is still not followed through: the field names a base passes on reach
`setattr` from a list, one of several, and the primary key a model inherits escapes on the
way to `Field.bind`. The yardsticks report the same as before, in the same time.

#### Following a model whose base is a model

Two more rounds, each a fact about types the inherited model's making stopped on:

- **`x is False` and `x is True`** are known, as `x is None` was: an object, number, string,
  class or function is neither. peewee's `if pk is not False:` set the primary key on one path
  only, so the key a base model left was `AutoField | None`, without its name.
- **A loop over a tuple runs its body for each item**, as one over a dict's known keys does
  (`for b in bases`).
- **`isinstance` of a function or method** against a class of the project is `False`.
- **`k in d`, for a dict, compares `k` with the keys only**, not the values. Comparing it with
  every field the namespace held followed each field's `__eq__` and five other operators,
  which made an `Expression` each time: making a model took more than 100,000 statements, and
  now takes under 5,000.
- **A dict with nothing in it holds no key**, and `None` or a number is never one of its
  string keys.
- **`type(name, bases, namespace)`** makes a class of the project's: a subclass of the one
  base, holding what the namespace holds, when the base is made by `type` and the namespace
  refers to no object. Before, it handed the base and namespace to code not followed. peewee
  makes each model's `DoesNotExist` this way.
- **A set of strings written out holds those strings**, and `set(d.keys())` the keys of a dict
  known one by one, up to 64 of them: `"fields" in inheritable` is `False`.
- **`a | b`** in an expression is the union of two sets or dicts, the bits of two numbers, or
  what an object's `__or__` gives. Anything else is not known, and never reported. `|=`
  changes a set in place, which is not modelled.
- **A metaclass of the project's whose only base from outside is `type`** has the values its
  body gives it, other than `type`'s own descriptors (`__name__`, `__doc__` and the like).
- A copy of something not known holds something not known, rather than not being followed.

A base model, made with a subclass after it, now keeps its `_meta`, primary key and database.
The model inheriting from it gets as far as its own fields: `for name, field in fields`
binds each field, so the joined passes of that loop see a field with attributes set on one
path only, which then may have any. Following that loop item by item needs a list's items
known in order, as a dict's keys now are.

| Mutants, caught (errors) | toolz     | peewee   | bottle   | Flask    | the 68  |
| ------------------------ | --------- | -------- | -------- | -------- | ------- |
| Before these rounds      | 178 (115) | 178 (99) | 156 (66) | 168 (79) | 7 (3)   |
| After                    | 178 (116) | 178 (99) | 156 (66) | 168 (79) | 7 (3)   |

The yardsticks report the same as before, in 14 seconds instead of 18.

### Does a changed signature give a mistake away?

An idea tried and set aside. A third of the mistakes are reported by no tool, and most of
those cannot be proven wrong. The checker infers what every function requires, so a mistake
might show as a change in that, whether or not anything can be proven:
`mutate.py --signatures` records how the inferred signatures differ from the unchanged
project's, and `sigdiff.py` sets that beside what the tools reported.

| Of the mistakes no tool reported                | toolz    | peewee   |
| ----------------------------------------------- | -------- | -------- |
| All                                             | 73       | 79       |
| A signature changed                             | 17       | 32       |
| The same, not counting a renamed function, whose name is the change | 15 of 71 | 16 of 63 |
| `None` passed for an argument                   | 5 of 18  | 7 of 16  |
| Arguments swapped                               | 3 of 27  | 3 of 20  |

For the wrong arguments that nothing else catches, a signature changes about one time in
five. And when it does, the change mostly repeats the edit: `Callable[[Unknown], Unknown]`
becomes `Callable[[None], Unknown]`, or `values` becomes `values_x`. A few say more
(`mapcat(func: Callable, seqs: Iterable)` losing both requirements), but not enough to build
on. A wrong argument changes a signature only when it is one of the enclosing function's own
parameters, and usually it is a local value.

## Known hazards

A hazard is a case where the checker gives a confidently wrong type, which can select the wrong
branch or produce a false error, or where it does not finish. Hazards come before new coverage.
When one is found, add it here with a repro.

Every fixture is also run in real Python by `tests/ground_truth.rs`, which fails if a revealed
type does not admit the value Python has there, or an error is reported on a statement that
runs without raising. Of what the checker says across the 142 single-file fixtures, Python gets
to see 517 of 568 revealed types and 100 of 135 errors; the rest are on paths a run does not
take. It does not cover the fixtures made of several files, and it only sees the paths the
fixtures exercise: it keeps what has been found from coming back, and does not replace a review.

Six independent reviews have written adversarial programs and compared the checker's answers
with what Python does. The first found twenty hazards, the second sixteen, the third twenty, the
fourth twenty-one, the fifth twenty-one and the sixth thirty-three. Those are fixed (one of the
fourth's is kept, by rule: row 5 of its table), with the first review's cases in
`tests/fixtures/hazards.py` and `tests/fixtures/scripts/` and the repros of the others kept
whole in `tests/fixtures/review/`.

### Found while measuring

| # | Hazard | Repro | Now |
| - | ------ | ----- | --- |
| 1 | A name a star import binds and the module binds again was taken, in a function defined before that, to be the imported value: peewee's `examples/graph.py` does `from peewee import *` and then defines its own `Node`, whose methods call `Node.select()`, which peewee's `Node` lacks | `star_import_shadowed/` | It is rebound: what a function reads under it is not known where the function is defined. |
| 2 | A call in the arguments of another (`lookup(zip(keys, values))`) lost count of the conditions around the statement, so a name read there under a later `if`, which made sure it was assigned, was warned of as maybe unbound: Ansible's `cmd.append(','.join(group_diff))` and three more, and peewee's `pks` once its loop's `else` was modelled | `unbound_names.py` | The conditions around the outer call are counted while a call in its arguments is evaluated. |
| 3 | Past a loop that did not go round, inside another loop, a name was warned of as unassigned the first time through the outer loop, when each iteration of the inner loop that left it unassigned did so for a reason of its own (a `try` left by an exception): peewee's `model_attr` | `unbound_names.py` | Where the iterations' reasons differ from the way in, not going round is one of the reasons for the way in. A loop keeps its number each time it is inferred, so the loop around it still settles. |
| 4 | A `for` over a tuple known not to be empty was taken to maybe not go round: rich's `pick_bool(False)`, whose loop returns from its first iteration, was warned of as reading its loop variable unassigned after the loop | `unbound_names.py` | It goes round at least once: past it are only the ends of iterations, and if no iteration ends, nothing gets past it. |
| 5 | A loop that defined a function, or called one that did, never settled: each pass made a new function, and the call a new frame for it to close over. Out of passes, the loop forgot everything the program held, other modules' variables included. peewee's `_resolve_model_columns` builds converters with `safe_python_value(...)` in a loop, after which `multi_types` was `Unknown` everywhere | `loop_defines_function.py` | Each pass gives the same runs the same numbers and the same definitions the same functions, as it gives the same loops the same numbers, so the passes end alike. A run whose functions nothing can reach any more is not kept. |
| 6 | `isinstance(value, multi_types)`, with `multi_types` a tuple of builtin classes the module binds once, was not decided, so following `Value(1)` warned that iterating over `1` may fail; it also left `range`, `slice` and `memoryview` out of the builtin classes it knows, and did not decide a class of `types` | `isinstance_tuple_variable.py` | Decided as for the tuple written out. A class of `types` (`GeneratorType`) is not the type of a builtin value, except `NoneType` for `None`. |

### Found by the sixth review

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
| 8 | A function replaced from another module (`appmod.load = ...`, `mock.patch("appmod.load")`, `mock.patch.object(appmod, "load")`, `@mock.patch("__main__.f")`) was still followed, and what it required still held | `function_replaced_from_another_module/` | A function so replaced is not followed, and what a function that calls it requires no longer holds. |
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

### Found by the fifth review

One row per underlying cause, most serious first. The repro is the file or directory of that
name in `tests/fixtures/review/`. The fifth review looked at what was added since the fourth:
`try` and `with`, the three decorators, generators, names and attributes, unset attributes and
the standard library's stubs. It tried about 250 cases.

| # | Hazard | Repro | What the checker does now |
| - | ------ | ----- | ------------------------- |
| 1 | Private names (`self.__helper`, `cls.__count`): reads were mangled, the class body's own definitions were not | `name_mangling_class_body.py` | A name bound or read in a class body itself is mangled as Python does, `_Class__x`; so is what the unset-attribute check compares. |
| 2 | What a generator gives was worked out from the state where it is made, though its body runs when it is gone through | `generator_body_run_at_call.py` | Worked out as for a definition: what exists now holds nothing known. A generator expression gives `Iterable[Unknown]`. Either is precise when handed straight to `list`, `tuple`, `set`, `dict`, `sum`, `any`, `all`, `sorted`, `min` or `max`, which go through it at once. |
| 3 | A module first run on one branch was taken to have run on every path | `module_run_on_one_branch/` | At a join, a module that has run on one path only holds nothing known. |
| 4 | A module first imported inside a function or a loop was later run from scratch | `module_first_imported_in_a_call/` | It may have run, and been changed, unseen: once run, what it holds is not known. |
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

### Found by the fourth review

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
| 18 | Smaller false errors | `class_body_locals.py`, `function_defaults_assigned.py`, `documented_limits_now_false_errors.py` | `locals()` or `vars()` in a class body leaves the class open. `globals()`, `exec`, `eval`, and `locals()` at module level, forget the module's names. A function whose `__defaults__`, `__kwdefaults__` or `__code__` is assigned is no longer checked against its definition. What is called in an annotation may run at any time. |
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

### Found by the third review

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
| 10 | Assigning `__class__` or `__bases__` | `class_reassigned.py` | An object nothing is known about is not known to be of the class it was made as; a class whose `__bases__` was assigned inherits from nothing known. |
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

### Found by the second review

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
| 17 | An operator that is not modelled (`in`, `%`, a slice, `del o[k]`) did not run the dunder that answers it. Found while documenting row 9, not by the review | An instance read by such syntax is forgotten. `del o[k]` now runs `__delitem__` (see Objects copied through `__dict__`), and `%` runs `__mod__` (see What a loop makes, and what goes through builtins). |
| 18 | A copy of an object taken part way through an expression went stale: `first(a, poke(a))` read `a` as it was before `poke` changed it. Found when moving to the object store | Objects are held by reference, so there are no copies to go stale. |
| 19 | What a function did on a path that returned early was lost: after `if c: g.v = "s"; return`, `g.v` was still `Literal[1]`. Found when moving to the object store | The state after a call is the join of the state at every `return`. |

Fixing these made the checker follow more code, and on Django's source two things then grew
without bound. Both are fixed and have a case in `tests/fixtures/review/`: bookkeeping that
doubled at every join of two paths (`growth_joins.py`), and a bound method stored in a variable
that became a union with one more member each time its object changed
(`registry_decorator.py`).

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
  taken for the class's when a function defined earlier calls it.
- `globals()` or `exec` in a function that is run without being followed, and `setattr` on
  a module, can change anything without a trace.
- A module that two programs import is checked in the state the first of them made.

### Modules missing in the target version

`import::missing-module`, added for bottle's `import cgi`. On the yardsticks, with the default
target of Python 3.15:

| Project            | Warnings | Real bugs among them |
| ------------------ | -------- | -------------------- |
| bottle             | 1        | 1: `import cgi` at the top of `bottle.py` (the bug pyright found) |
| Django 1.10        | 3        | 3: `import cgi` in `core/handlers/wsgi.py`, `core/management/templates.py` and `http/multipartparser.py`, so Django 1.10 cannot be imported on 3.13 |
| the others         | 0        |                      |

Four imports of removed modules are left alone, rightly: bottle's two `from imp import
new_module` are under a test of the version and in the Python 2 branch, Flask's tests import
`imp` in a `try` that catches `ImportError`, and Django's `import imp` is in the `else` of `if six.PY3:`. bottle's plugins import `distutils` in their `setup.py`, which works where
setuptools is installed, as it is wherever `setup.py` is run. The check costs nothing
measurable.

### Circular imports

`import::circular`. On the unchanged yardsticks it reports nothing, rightly: each is imported
by its users without failing. To measure what it catches, cycles were seeded into copies: for a
module A whose top level does `from <pkg>.B import X`, `from <pkg>.A import Y` was added at the
top of B, Y a function or class A defines, and Python imported A first and B first, each in a
fresh interpreter.

| Package | Seeded | Python fails on a circular import | duckproof reports | Missed |
| ------- | ------ | --------------------------------- | --------------- | ------ |
| rich    | 40     | 38 (2 more stop first at a missing package: `pygments`, `markdown_it`) | 40, all errors | 0 |
| toolz   | 22     | 20 (2 more stop first at a missing `pytest`) | 22, all errors | 0 |
| Flask 0.12 | 34   | not known: `werkzeug` is not installed | 29, all errors | 5 |

The four that Python could not confirm are cycles by construction, failing as reported once
the missing package is there. Flask's five misses are all seeded into `_compat.py`, which calls
`exec`, so what it binds is not all known; until a first version of the check stopped taking a
read of `sys.modules` (`sys.modules['__main__']` in `app.py`) to mean the same, it reported 10.
The check costs nothing measurable (Django about 4.5s, as before).

## What to work on next

Ranked by how many injected mistakes each would catch (see Does
it catch mistakes?), then by what the yardsticks need.

| # | Work                                              | Why                                                        |
| - | ------------------------------------------------- | ---------------------------------------------------------- |
| 1 | Stubs: the rest of the standard library, and third-party packages | Typeshed's standard library stubs are built in: which names a module has, the signatures of its functions and classes, and what objects of its classes have. Generic classes are followed through the stubs. Next: what toolz's remaining `inspect.Parameter` misspellings are read through, slices (`params[skip:]` is `Unknown`) and a `sigspec` handed in as a parameter; and stubs and typed packages found in the project's environment (PEP 561), which the Django app needs: 50 missed there, every inheriting class being from Django or REST framework. |
| 2 | The bugs already in the yardsticks                 | pyright found 12 real bugs in the unchanged yardsticks, and duckproof found none of them (see What pyright reports on code that works). Eight fall into three kinds. The first, a local read before it is assigned, is done: both such bugs are now found. The second, `None` reaching a function that cannot take it (five), is looked into and not done: each needs something different, and reporting values that may be `None` found no bugs and 10 false errors (see Values that may be `None`). The third, a standard library module missing in the target version (one), is done: it is found, with three more like it in Django (see Modules missing in the target version). |
| 3 | Operators where neither side is known             | `a + b` with two parameters requires nothing of either, since either may answer. |
| 4 | Statements the checker does not model             | Such a statement hands every object it reads to code that is not followed, classes included: one `for` with a nested target that tested `isinstance(x, Blueprint)` left every call through `self` in Flask's `Blueprint` unchecked (see Nested unpacking). Nested unpacking, `a = b = v`, `assert` and a loop's `else` are now modelled (see Asserts, chained assignments and loop `else`). `del o[k]` is modelled too, and a call with unpacking that is not known is now a call of code not followed rather than an unmodelled expression (see Objects copied through `__dict__`). Unpacking into attributes or items (`self.x, self.y = x, y`) is now modelled too: in an `__init__` it made every instance of the class `Unknown`. A slice assignment (`sys.meta_path[:] = ...`), `del` of a name or an attribute, starred unpacking in an assignment and augmented operators other than `+ - * / %` still are not; and a class only tested against there (`isinstance`) could be spared. |
| 5 | Swapped arguments                                  | A warning when two arguments are each named after the parameter the other is passed as catches 41 of 116 injected (see Swapped arguments). The rest are mostly values named after nothing in the callee; a function imported inside a function from a module still being imported is not looked at. |
| 6 | Python 2 code                                      | Python 2 is parsed (a fork of Ruff's parser with a Python 2 mode), checked as the Python 3 code that does the same, and its implicit relative imports are followed. On Ansible 1.9.6 every file parses, and the 12 errors outside its pasted-in snippets are all real bugs (see Ansible 1.9.6). Left: Python 2's own semantics where they differ (a branch only Python 3 takes is followed, `/` divides as Python 3 does), its standard library (nothing resting on typeshed is said of it), `import a.b` of a sibling package `a`, left unresolved, and Ansible's snippets, pasted into modules as text. |

## How objects are tracked

An instance, list, set or dict is held by reference. What it contains is kept once, in a store
that is part of each path's state and is joined where paths meet. This replaced holding a copy of
the object in every variable, which needed every copy to be found and updated on each change.

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| One object under several names            | Yes     | A change through any name is seen through all of them, including names in a caller, a closure, another object or a half-evaluated expression. |
| A value that may be one of several objects | Partial | It becomes one object that stands for any of its class or kind and holds what either may. Writes through it never replace, they only add. |
| Objects made in a loop                    | Partial | Each pass makes a new one; where passes meet they fold into one that stands for all. |
| Objects reachable only from an unknown value | Partial | Forgotten at the point they stop being named; see row 10 under Known hazards. |
| Reclaiming objects nothing refers to      | No      | They stay in the store until the run ends. Not a problem at the size of Django's source. |

## Type annotations

An annotation is taken on trust: Python does not enforce it, so nothing that rests on one is
reported as an error. A mismatch with an annotation is a `type::annotation` warning, and any
other diagnostic worked out from a declared type is a warning too, with a note saying so.
Errors remain what can be proven.

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| Parameter and return annotations in `signatures` | Yes | Shown as written, in place of what was inferred. JSON has `annotation` and `returns_annotation` beside the inferred `constraint` and `returns`. |
| An argument that does not fit the parameter's annotation | Yes | A warning, unless the body proves the call fails, which is the error it was before. |
| A body that returns what the function is not declared to | Yes | A warning at the definition.                                  |
| A call that is not followed                | Yes     | Gives what the function is declared to return, marked as declared. A call that is followed gives what the body returns. |
| A function whose body is `...`            | Yes     | With a declared return, it is a declaration: a call is not followed, and gives what is declared. Its arguments are handed to code that is not seen. Without a declared return it is an ordinary function that returns `None`. |
| A constructor that is only declared       | Yes     | Calling the class gives an instance with what the class declares. |
| What is worked out from a declared value   | Yes     | `declared_int + "s"` is a warning, not an error. The mark is carried through expressions and into objects, and `reveal_type` says when a type is declared. |
| An annotated parameter inside its own body | No      | Still collects what the body requires of it, as an unannotated one does, so that what can be proven about a call still is. Its declared type is not used there. |
| `int`, `float`, `str`, `bool`, `None`     | Yes     | `float` accepts an `int`, and `int` a `bool`.                      |
| `list[T]`, `set[T]`, `dict[K, V]`, `tuple[A, B]` and their `typing` names | Yes | `tuple[T, ...]` says nothing. |
| `Optional[T]`, `Union[A, B]`, `A \| B`, `Literal[...]` | Yes |                                                          |
| `Callable[[A], R]`, `Iterable[T]`, `Iterator`, `Sequence`, `Collection` | Partial | That it can be called, or iterated over; not with what. |
| A class of the project                    | Yes     | By name, quoted or not, as the name is bound in the function's module when the call is checked. An instance of an unrelated class does not fit; one of a class with a base outside the project may. |
| `Any`, `object`, a name that is not known | Yes     | Says nothing.                                                      |
| `TypeVar`, generics of the project's own, `Protocol`, `TypedDict`, `Self`, `Type[C]` | No | Say nothing. |
| What a class declares its instances have  | Yes     | `name: T` in the class body and `self.name: T` in a method. A declared instance (from a call that is not followed) has those attributes, as declared; nested a few levels deep. An object the program makes itself has what its constructor gave it, not what is declared. |
| A declared object handed to code that is not followed | Yes | Keeps what it is declared to be: that holds whoever has it. |
| `.pyi` stubs                              | No      | The next step: a file of declarations in place of, or beside, a module. |

## Duck constraints

What the checker infers a parameter must provide, from how the function body uses it.

| Source of the constraint                         | Status  | Notes                                                              |
| ------------------------------------------------ | ------- | ------------------------------------------------------------------ |
| Attribute read (`p.x`)                           | Yes     | Not a `__dunder__` read by name: every object has some of those, so `p.__class__` requires nothing. |
| Read on only some paths                          | Yes     | Optional: `Protocol[x?]`.                                          |
| A path that handles `None`                       | Yes     | `None \| Protocol[x]`. A path that raises does not count.          |
| Read guarded by `hasattr` / `isinstance`         | Yes     | No requirement. "Has `y`, or else has `x`" cannot be expressed.    |
| Passing the parameter to another function        | Partial | Only as a bare name, and only attribute requirements carry over. If the function may set attributes on it, what is read from it afterwards is optional. |
| Method call (`p.m(1)`)                           | Yes     | Requires `m`, callable with that many arguments and those keywords. The method may set attributes, so what is read from `p` afterwards is optional. |
| Chained read (`p.a.b`)                           | Partial | Requires `a`; nothing about `a.b`.                                 |
| Calling the parameter (`p(1)`)                   | Yes     | `Callable[[int], Unknown]`: the number of arguments and the keywords. Calls that differ in number give `Callable[..., Unknown]`. |
| Call guarded by `callable(p)`                    | Yes     | No requirement.                                                    |
| What the callable must accept or return          | No      | Argument types are shown but not checked against the callable's own constraints; the result's uses are not followed. |
| Passing the parameter to `map` as the function   | Yes     | Callable with one argument per iterable.                           |
| Passing it to `filter`, or as `key=`             | No      | These allow `None`, which cannot be expressed alongside callable yet. |
| Looked through by `in` (`x in p`)                | Yes     | Requires `__contains__`, or that it be iterable: `None`, a number, a function, or an object of a class with none of `__contains__`, `__iter__` and `__getitem__` cannot be passed. |
| Iterating in `yield from` or `*p`                | No      | Not modelled.                                                |
| Iterating over it (`for x in p`)                 | Yes     | `Iterable[...]`. How the loop body uses the loop variable becomes what each element must provide, through nested loops and calls too. |
| Unpacking it (`a, b = p`, `for k, v in p`)       | Partial | Requires it to be iterable; the unpacked parts are not followed.   |
| Passing it to a builtin that iterates            | Partial | `list`, `tuple`, `set`, `sorted`, `sum`, `min`, `max`, `any`, `all`, `enumerate`, `iter`, `zip`, `map`, `filter`. |
| Subscripting it (`p[0]`, `p["k"]`)               | Yes     | Requires `__getitem__`; assigning to an item requires `__setitem__`, and deleting one (`del p[0]`) `__delitem__`. What the item must provide is not followed. Slices are not modelled. |
| Operators (`p + 1`, `2 * p`, `p < 1`, `-p`)      | Partial | Requires the method that answers (`__add__`, `__rmul__`, `__lt__`, `__neg__`) when the other operand is a number, string, `None` or builtin collection, which cannot answer for the parameter. With two unknown operands either may answer, so nothing is required. `+ - * / %` and the orderings only; `==` is always answered; `p += 1` requires nothing, since `__iadd__` may answer. |
| `len(p)`                                         | Yes     | Requires `__len__`.                                                |
| Attribute write (`p.x = 1`)                      | Yes     | An attribute the body sets is not required, and reading it afterwards is not either. |
| Use through an alias (`q = p; q.x`)              | Yes     | A plain name assigned the parameter, or another such name, stands for it: what is read, called, narrowed, tested or looped over through it is the parameter's (`q = p; if q is None: return` accepts `None`). Once either is assigned something else, or the paths into a join disagree, they are two variables again. Not a name of another function, one code that is not followed may rebind, or one assigned in an unpacking. |
| Reads inside a comprehension                     | Yes     | Constrain the parameter like any other read: `[s.x for s in shapes]` requires `Iterable[Protocol[x]]`. |
| Reads inside a lambda                            | Partial | Constrain the lambda's own parameters. A parameter of the enclosing function read inside a lambda is not constrained by that. |
| Type annotations                                 | Partial | Shown in the signature and checked at calls, as a warning; see Type annotations. Not used to say what a parameter is inside its own body. |

## Checks

| Diagnostic                    | Reported when                                                              |
| ----------------------------- | -------------------------------------------------------------------------- |
| `syntax::error`               | The file does not parse, as Python 3 or as Python 2 (the errors are those of whichever parses it better). Then it is not run: what the parser recovered is not the program (Python would run none of it), so nothing else is reported from it but its imports, and what it defines is not known to the files that import it. |
| `type::duck-constraint`       | An argument lacks an attribute the callee requires on every path, does not define the method that answers an operator, subscript or `len` the callee uses it with, cannot be called the way the callee calls it, or cannot be iterated (or its elements do not provide what the callee's loop uses). A number or builtin collection is checked against the operator methods its class defines on Python 2 and 3 alike: a set or frozenset has no items (`first({1, 2})` for `seq[0]`) and of arithmetic only `-`; a tuple or string has no items to change or delete; a list, tuple or string has no `-`, `/`, negation, or `+` with a number on the left; a dict has no arithmetic; and a number is neither subscriptable nor sized. A value only an annotation says is one may be of a subclass that defines the method: that is a warning. |
| `type::not-callable`          | A value that certainly cannot be called is called.                         |
| `type::not-iterable`          | A `for` loop, or a builtin that goes through its argument (`list`, `tuple`, `sorted`), is given a value that certainly cannot be iterated. Nothing after it runs. |
| `type::missing-attribute`     | An attribute is read from an instance whose class certainly lacks it, or from `None`; or from a class of the project, or a module of the project, that neither binds it nor may be given it. A class with a base or metaclass outside the project, or `__slots__`, may have anything. A name assigned as an attribute of anything but `self`, anywhere in the project, may have been given to it. A module's `__getattr__` is followed with the name read, and the read fails only if it raises on every path; while the module is still being imported and has not yet defined it, it is not asked. A class's `__getattr__`, and a descriptor's `__get__`, are followed when they are the project's, and the read gives what they return (see Attributes answered by the project's own code). |
| `type::may-fail` (warning)    | A call fails inside the function, for the arguments it is given, on some paths but not every one: past a test of unknown outcome, or in a loop; for a test of a `unittest.TestCase` class, likewise. Not for a function defined during the call, a generator expression or `map` that has not been gone through, nor inside a `try` that catches the failure, nor, inside a function, on the branch of a test of what an object gets from its class (`if table.join_type:`) that the value the class holds rules out. |
| `type::failing-call`          | A call fails inside the function for the arguments it is given: following the call reaches an error on every path. Reported at the call, with the line that raises. Also a test of a `unittest.TestCase` class, run as unittest runs it once the module is imported (`setUp`, then the test, on a new object of the class): reported at the test's `def`, or at the class for one it inherits from another file, unless what fails is already reported in the file. |
| `type::arity`                 | Too many positional arguments.                                             |
| `type::missing-argument`      | A parameter without a default gets no argument.                            |
| `type::keyword-argument`      | An unexpected keyword, or two values for one parameter.                    |
| `type::unsupported-operand`   | `str` combined with a number by `+`, `-` or `/`, or two `str` by `-` `*` `/`. |
| `type::division-by-zero`      | Dividing by a number known to be zero.                                     |
| `type::index-out-of-range`    | A known index beyond the end of a tuple.                                   |
| `name::undefined`             | A name is read that nothing binds in any scope it could be looked up in, and that is not a builtin: a binding anywhere in the file counts, before or after, on any path. Not reported in a file that may bind names unseen (`exec` or `eval` without a namespace of their own, unless only Python 2 runs them; `globals()`, `locals()` at module level, `sys.modules[__name__]`, a star import from outside the project), nor inside a `try` that catches `NameError`. A warning in a file that reaches into `sys.modules` otherwise, through which it could be given names, and not at all for a name the project assigns as an attribute of something. |
| `name::unbound`               | A function reads one of its own variables (a parameter, or a name it binds anywhere, not counting comprehension variables and names declared `global` or `nonlocal`) where no path to the read has assigned it: Python raises `UnboundLocalError`. Inside a call being followed, where the arguments decide the way through, it is reported at the call (`type::failing-call` or `type::may-fail`). Not in a file with syntax errors, which may have lost what binds it, nor inside a `try` that catches `NameError`. |
| `name::maybe-unbound` (warning) | A function reads one of its own variables that some paths to the read assigned and one of these did not: one that took another way through an `if` (or `and`, `or`, a conditional expression) at no shallower a depth of conditions than the read, or the first time through a loop the read is in. Not for a path that left a `try` or `with` block part way, by an exception, nor past a loop that did not go round: these are seldom what happens. Not for a read under a condition entered after the paths joined, which is often what makes sure the name was assigned (`if not forced: reply = ask()` then `if forced or reply == "yes"`). Reported once: past a read, the name is assigned. |
| `import::missing-name`        | `from module import name`, where `module` is a module of the standard library whose stub has no such name, as a warning, or a file of the project that binds `name` nowhere, has no submodule of that name, no module-level `__getattr__`, and no star import that may bring it in. Not reported inside a `try` that catches a failed import, nor when any file sets an attribute of that name on anything, nor from a package when a file of the project reaches `sys.meta_path` or `sys.path_hooks` (an import hook may make up the submodule). A warning when the only way the module could get the name is through `sys.modules`, which a file of the project reaches into. |
| `type::missing-attribute` (warning) | An attribute is read from a module of the standard library whose stub has no such name or submodule. A warning: a stub may not list everything a module has at run time. Not on a path only Python 2 takes (a branch whose test is certainly false on Python 3, such as `if six.PY2:` or the `else` of `if PY3:`), nor for a name asked about with `hasattr` or assigned as an attribute anywhere in the project, nor inside a `try` that catches `AttributeError`. |
| `import::missing-module` (warning) | An import of a module of the standard library that the version of Python the code is to run on does not have, by typeshed's `VERSIONS`: removed by then (`cgi` after 3.12), or not added yet (`tomllib` before 3.11). The version is given by `--python-version`, and is the newest typeshed knows of otherwise; on Python 2 nothing is said. Not inside a `try` that catches a failed import, nor in a branch of an `if` whose tests ask the version (or that runs only on Python 2), nor for `distutils`, which setuptools provides. A warning: a package installed beside the code may provide the module (`legacy-cgi`, say). |
| `import::circular`            | Modules of the project import each other, and one reads a name from another that is still running and binds it only further on: `from M import name`, or `M.name` at the top level or in a class body, decorator or default. The order they run in is replayed from the top level of each, taking only imports that certainly run; a name bound anywhere in an `if`, `try` or loop counts as bound. An error when the cycle fails whichever of its modules is imported first. A warning when it fails only from some, and a file nothing in the project imports starts it from one of those. Not for a module that may bind names unseen (`exec`, `globals()`, `sys.modules[__name__]`, a file that does not parse), defines `__getattr__`, or rebinds the name with `global` in a function, nor for dunder names. |
| `type::arity`, `type::annotation`, `type::duck-constraint` from stubs (warnings) | A call of a function or class of the standard library that no signature in its stub takes, or whose every signature declares an argument it certainly does not fit (aliases in the stub followed; `None`, or a value `None` on some path, where the declared type is a class or a protocol `None` lacks a member of); and an argument that breaks a requirement a function's parameter has from such a stub (`take(2, None)` when `take` passes its `seq` to `itertools.islice`). Not inside a `try` that catches the failure, nor on a path only Python 2 takes. |
| `type::unset-attribute` (warning) | A method reads from `self` an attribute that no class the object may be of ever sets: not the class, the classes it inherits from, nor any subclass in the project, in their bodies, their `__slots__`, or through `self` in their methods. Left alone: a class with a base or metaclass outside the project, a decorator, `__getattr__` or `__setattr__`, a method that sets attributes on `self` by a name not written out or through `self.__dict__`, a mixin (named `...Mixin`), or a class an object of which, or of a subclass in the project, finds a method that raises `NotImplementedError` (not one that replaces a method a base writes, which says it is not supported); a name assigned on anything but `self`, or asked about with `hasattr`, anywhere in the project; a read inside a `try` that catches `AttributeError`. A warning because code outside the project may set it. |
| `type::unread-attribute` (warning) | A private attribute (one leading underscore, not a dunder) set through `self` that nothing in the project reads, where a private name within two edits of it, of at least four characters, is read: likely a misspelling. A read is any attribute read or `del`, a name read, `+=` and the like, or the name as a word in any string (`getattr(o, "_x")`, `__slots__`). Left alone: an attribute set in a function that is no method, or in a class with a base outside the project or `__getattribute__`, or one taken to be replaced. A warning because it may be kept only to hold a reference, or read by code outside the project. |
| `type::annotation` (warning)  | An argument, a returned value or an assigned value certainly does not fit what an annotation declares. Python does not enforce annotations, so this is not an error. |
| `type::swapped-arguments` (warning) | Two positional arguments of a call to a function or method of the project are each a name (or `obj.name`) spelled as the parameter the other is passed as: `has_keywords(sigspec, func)` where the function is `has_keywords(func, sigspec)`. A call through `self` in a method, or of a function the module defines further on, is checked once every class and module is known. Not when the two names differ in one word only and those words are opposites (`old` and `new`, `src` and `dst`): passing `new_model, old_model` to `(old_model, new_model)` is often deliberate, nor through the `self` of a method with a decorator (its first parameter may not be the object), nor inside a call being followed. A `classmethod` or `staticmethod` called through `self` is checked. A warning: it is a likely mistake, not a proven one. |
| `reveal::type`                | `reveal_type(expr)` is called (information, not an error).                 |

| Not reported                                        | Notes                                                    |
| --------------------------------------------------- | -------------------------------------------------------- |
| Attribute read on a value that may be `None`        | By choice: paths are often correlated. On a value that is exactly `None` it is an error. |
| A value `None` on one path and not known on another | It is `Unknown`. Keeping the `None` found no bugs and 10 false errors on the yardsticks: see Values that may be `None`. |
| Possibly unbound names on unlikely paths            | Reached only by an exception part way through a block, or past a loop that did not go round; or read under a later condition. See `name::maybe-unbound`. |
| Unpacking the wrong number of values                |                                                          |
| A builtin whose operator method refuses the operand, or ordering a builtin | A builtin passed where an operator method is required is checked only for whether its class defines the method: `add_one([1])` for `n + 1` is not reported, since a list has `__add__` (which refuses an `int`), nor `small({})` for `n < (1,)`, since a dict orders on Python 2 though not on 3. Attribute reads on builtin values are checked, against typeshed's stubs: `"a".foo` is a `type::missing-attribute` warning. |

## Statements

| Statement                                      | Status  | Notes                                                                 |
| ---------------------------------------------- | ------- | --------------------------------------------------------------------- |
| `x = v`, `o.attr = v`, `o[k] = v`, `a, b = v`  | Yes     | Unpacking into names, attributes and items, and into tuples of them nested in it (`a, (b, c) = v`, `self.x, self.y = x, y`). Attributes and items are set from temporaries, left to right, each object read just before it is set, as Python does. |
| `a = b = v`                                    | Yes     | `v` is evaluated once, into a temporary, and assigned to each target, left to right. Not modelled if one of the targets is not. |
| Starred unpacking                              | No      | The names become `Unknown`.                                           |
| `x += v` (`+ - * / %`)                         | Yes     | On a name or attribute. `x = x + v`, except on a list, which is extended in place, and on an instance, which is forgotten since `__iadd__` may do anything. `\|=` and `-=` change a set or dict in place. |
| `x //= v` and other operators                  | No      | The name becomes `Unknown`.                                           |
| `x: T = v`                                     | Yes     | The value is what `v` is; a warning if that does not fit `T`. A bare `x: T` binds nothing. |
| `def`                                          | Yes     | See Functions.                                                        |
| `class`                                        | Partial | See Classes.                                                          |
| `return`, `raise`, `pass`                      | Yes     |                                                                       |
| `if` / `elif` / `else`                         | Yes     | A condition with a known value selects its branch.                    |
| `while`, `for`                                 | Partial | Inferred to a fixpoint, never executed. A loop that has not settled after 8 passes forgets everything it could have changed. A `for` may unpack into nested tuples of names (`for i, (key, value) in ...`), as may a comprehension. A loop's `else` runs on the paths that leave the loop without `break` (never after `while True`), and what follows joins them with those that break out. A `for` over a tuple or string known not to be empty goes round at least once. |
| `break`, `continue`                            | Yes     |                                                                       |
| `try` / `except` / `else` / `finally`          | Yes     | The body is followed. A failure a handler catches is not reported, and the body ends there: `except AttributeError` catches a missing attribute, `except TypeError` a wrong call, a bare `except`, `except Exception` or a class that is not a builtin exception catches anything. A handler starts from wherever the body was left, so what the body changed is unknown in it. `finally` runs on the way out of a `return`, `break` or `continue`. `except*` is not modelled. |
| `with`                                         | Yes     | `__enter__` and `__exit__` of a project object are run. If its `__exit__` may return something true, what the body raises may be caught. A manager that may be one of several of the project's, one of which catches, a parameter, or a generator of the project written with `@contextmanager` that wraps its `yield` in a `try` with handlers, may catch. A context manager from a library outside the project is taken to let exceptions through, unless it is called `raises`, `assertRaises...`, `assert_raises`, `suppress` or `ignored`. `async with` is not modelled. |
| `match`, `async` statements                    | No      | Bodies are not checked. Names they bind become `Unknown`, and so does every object they read if they can run code. A class called in one has its constructor and methods run unseen. A `return` in one is a way the function may end. |
| `import`, `from ... import`                    | Partial | Followed between the files being checked; see Modules and builtins.   |
| `assert`                                       | Yes     | As `if not test: raise AssertionError(msg)`: what follows sees the test hold, as Python runs without `-O`. A test known to be false ends the path. |
| `del`                                          | No      |                                                                       |
| `global`, `nonlocal`                           | Yes     | The assignment lands in the scope named, also when the declaration is inside a statement that is not modelled. |
| `async for`, `async with`                      | No      |                                                                       |

## Expressions

| Expression                                  | Status  | Notes                                                              |
| ------------------------------------------- | ------- | ------------------------------------------------------------------ |
| `int`, `float`, `str`, `bool`, `None`       | Yes     | Integers beyond 64 bits are `Unknown`.                             |
| f-strings                                   | Partial | A `str`; the expressions in it are checked.                        |
| `bytes`, complex numbers                    | No      |                                                                    |
| Names                                       | Yes     | An unresolved name is `Unknown`, not an error.                     |
| Attribute read                              | Yes     |                                                                    |
| Call                                        | Partial | Positional and keyword arguments. `*` and `**` of a tuple, list or dict written out, of the `*args` and `**kwargs` the function was given, or, last and with nothing else passed that runs code, of a name or `name.attr` holding a tuple, or a dict with one known string key, which may or may not be passed. Other unpacking is a call whose arguments are not known. |
| `+ - * /`                                   | Partial | Numbers and strings, folded when known. On an instance, the class's `__add__` (and the like) is called. A list times `0` is empty. |
| `%`                                         | Partial | Numbers, folded when known, with the sign of the divisor; modulo by `0` is an error. A string formatted with values is a string, unless they may be a string of a class with its own `__rmod__`; what shows each value (`__str__`, `__repr__`, `__int__`) runs. On an instance, the class's `__mod__` is called. |
| `// ** @ & \| ^ << >>`                      | Partial | The operands are checked; the result is `Unknown`, and an object among them may have been changed by its method (`__floordiv__`). |
| `not`, unary `-`                            | Yes     |                                                                    |
| Unary `+`, `~`                              | Partial | As the operators above.                                            |
| `== != < <= > >= is is not`                 | Partial | A single comparison; chains are `Unknown`. On an instance, the class's `__eq__`, `__lt__` (and the like) is called. |
| `in`, `not in`                              | Yes     | The right side must be something `in` can look through: `None`, a number or a function is an error, as is anything but a string looked for in a string. On an instance, the class's `__contains__` is called. Known when both sides are known strings. |
| Chained comparisons                         | Partial | As the operators above.                                            |
| `and`, `or`, `x if c else y`                | Yes     |                                                                    |
| List, tuple, set, dict displays             | Partial | No `*` / `**` unpacking inside them.                               |
| Subscript (`o[i]`)                          | Partial | Lists, tuples, dicts, strings, and instances through `__getitem__`. On a value that may be several of these, what each gives. A slice (`o[1:]`) is `Unknown`, its operands checked. |
| `yield`, `yield from`, `await`              | Partial | The operand is checked, and a `yield` adds to what the generator gives. The value of the expression itself is `Unknown`. |
| Lambda                                      | Yes     | A function whose body is one expression: called, checked and closed over like any other. |
| Comprehensions, generator expressions       | Partial | A loop that collects what each iteration produces, with its own variables. A generator expression runs as it is consumed: where it is written it gives `Iterable[Unknown]`, unless it is handed straight to a builtin that goes through it at once (`list`, `sum`, `sorted` and the like). No `async for`, no nested unpacking in the target. |
| `x := v`                                    | Yes     | Inside an expression that is not modelled, the name becomes `Unknown`. |

## Functions and calls

| Feature                                        | Status  | Notes                                                                 |
| ---------------------------------------------- | ------- | --------------------------------------------------------------------- |
| Positional, keyword and keyword-only parameters | Yes    | Matched as Python does.                                               |
| `*args`, `**kwargs` parameters                 | Yes     | Bound in the body: `*args` to a tuple of the extra arguments, `**kwargs` to a dict of them. |
| Defaults                                       | Partial | Evaluated where the function is defined, for what they do. As a value, only a literal default is used; anything else is `Unknown`. |
| Evaluating a call with its argument types      | Yes     | Up to 32 calls deep, then the definition's return type.               |
| Recursion                                      | Partial | Cut off by the depth limit.                                           |
| Nested functions and closures                  | Yes     | Names resolve in the enclosing function as it is at the time of the call. After it has returned, the functions it defined share its variables and keep what they change. In a loop, a definition, and a call that defines functions, makes the same function and frame on each pass, as a summary of every iteration. Code that is not followed may run one: it may then rebind what it, or a function in it, declares `nonlocal`, and change the objects it reaches, but what it only reads is as it was. |
| Calls to a function defined further down       | Yes     | A call in a function to a module-level name that is not bound yet where the function is defined (a function defined further down, or the function itself) is checked once the module has run, against what the name then holds: the number of arguments and the keywords, and what the function requires of an argument known where the call is (`None`, a number, a string). Not when something rebinds the name, nor inside a `try` that catches `TypeError` (or, for what an argument lacks, `AttributeError`). |
| Inferring a definition                         | Yes     | Done on a copy of the state, without the current values of outer variables or of the objects that exist: the body runs later. |
| Arguments to code that is not evaluated        | Partial | Every instance passed becomes `Unknown` afterwards and every collection may hold anything, since the code may change them. A short list of builtins (`print`, `len`, `str`, ...) is known not to. |
| Decorated functions                            | Partial | The decorator is called like any other value (a function, a bound method such as `registry.add`, a class, an instance with `__call__`), and what it returns is what the name holds. One that is not known (a library's) gives `Unknown`. |
| `staticmethod`, `classmethod`, `property`      | Yes     | As decorators or called on a function. A static method is the function, read from the class or an object. A class method is bound to the class it is read through, so `Sub.create()` makes a `Sub`. Reading a property on an object runs its getter; `@name.setter` and `@name.deleter` keep the property, and assigning the attribute forgets the object. Stacked under another decorator, or made by `property(fget, fset)`, they are `Unknown`. Calls through `self` to one, and calls through `cls` in a class method, are not checked the way calls through `self` to a plain method are. |
| Functions held by code that is not evaluated   | Partial | A decorated function, one passed to such code, a method of an object passed to it, or a generator may run at any time. Every outer name its body reaches (directly or through functions it calls) is volatile: what it holds is never known. |
| Functions called by a statement that is not modelled | Partial | May have run by the time the statement ends: what they reach is forgotten once, not permanently. |
| Generator functions                            | Yes     | Calling one gives `Iterable[T]`, where `T` is what the body yields for those arguments, worked out as for a definition since the body runs later (precise when the generator is handed straight to a builtin that goes through it) (`yield from` gives what the other gives). The body is followed on a copy of the state that is then dropped, since it has not run. The number of arguments is checked as an error; what the body requires of them as a warning, since it fails only when the generator is gone through. The objects it gives are not followed: the generator holds them too. What is sent in, and what it returns in the end, are not modelled. |
| `async` functions                              | Partial | Calls are `Unknown`. The number of arguments is checked; what the body requires of them is not, since the call does not run it. |
| Functions passed as values                     | Yes     | Called when the value is known; a parameter that is called gets a callable constraint. |
| Calling a value that may be one of several things | Partial | Each is called from the same state and the outcomes are joined; errors are not reported. With more than four it is a call to unknown code. |

## Classes

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| Class attributes                          | Yes     | Read through the class or an instance. An object held in one (an instance, list, set or dict) is one object, followed as any other is, whichever way it is reached. |
| `__init__` and instance attributes        | Yes     | The constructor is evaluated per call. When it cannot be (too deep, `*args` it cannot bind), the result is `Unknown`. |
| Methods                                   | Yes     | Bound to the instance. What a method does to it is seen through every name for it. |
| Calls through `self` (`self.method(a, b)`) | Yes     | The number of arguments, the keywords, and what the method requires of each argument that is known where the call is made (`self.read(None)`). Also through another name for `self` (`me = self`), and in a function or lambda nested in the method that does not bind `self` itself, as long as the method never binds `self` to something else. Checked against the class's method and every replacement of it in a subclass: an error if none takes the call. A method that only raises or passes is a placeholder and is not checked against, nor is one that is decorated. Checked when every class is known. What the method requires is not yet passed on to the calling method's own parameters. |
| Checking `self` against a method's reads  | No      | By choice: attributes are often set by another method.             |
| Inheritance from project classes          | Yes     | Attributes, methods and the constructor are found along Python's method resolution order, with several bases too. |
| Inheritance from anything else            | Partial | A base that is not a class of the project (a framework class, a call, a `metaclass=` that is not the project's) makes the class opaque: an attribute it does not define is `Unknown`, and so is a value written in its body, which whatever made the class may have changed. Its own methods are found ahead of the outside base's; a later base's are not. A metaclass of the project is followed (see the `__new__` row). |
| `isinstance` with subclasses              | Yes     | Folds both ways unless the class is opaque.                        |
| Attributes read through the class (`C.x`) | Partial | The class's or a base's value; a method is a plain function, so `Base.method(self)` works. A miss is `Unknown`, not an error. |
| Attributes assigned on the class (`C.x = v`) | Yes     | Where it is assigned at module level or in a call being followed, the class holds the value on that path, and paths that meet join what they gave it (one that gave it nothing gives `Unknown`). Assigned in a function definition, whose body may run at any time unseen, the attribute is `Unknown` everywhere. A file starts from what the class's own module gave it. `setattr(C, name, v)` with a name worked out may replace anything: a value its body wrote is `Unknown`, a method is taken as written, and what is found through the class is a warning. |
| `obj.__dict__`                            | Partial | A class's is what the class holds, which cannot be written through. An object's, where it is only read (gone through, indexed, asked for its items), is what the object holds; anywhere else, reading it forgets the object, since attributes can be set through it. |
| `__call__`                                | Yes     | Instances of a class that defines it are callable.                 |
| `__iter__`, `__getitem__`                 | Partial | Instances of a class that defines either are iterable, unless it sets `__iter__ = None`. A loop, and a builtin that goes through an object (`list`, `tuple`, `sorted`), calls `__iter__` and the `__next__` of what it returns, or `__getitem__` with an index; `next(o)` calls `__next__`. `o[i]` calls `__getitem__`. |
| Operator and protocol dunders (`__add__`, `__eq__`, `__lt__`, `__bool__`, `__len__`, `__str__`, `__repr__`, `__contains__`) | Partial | Called where the language calls them: by the operator, by `if x:` and `not x`, by `len`, `str`, `print`. The reflected form (`__radd__`) is called too. `in` calls `__contains__`. `%` calls `__mod__`, and a string formatted with an object calls what shows it. For `__iadd__`, and for any operator that is not modelled (slices, `//`), the instance is forgotten instead. |
| `super()`                                 | Yes     | `super()` and `super(Class, self)` in a method, continuing along the order of the object's own class. In a nested function it is `Unknown`. The class named in `super(Class, self)` is not taken to be handed on, even in a call that is not modelled (`super(C, self).__init__(*args)`). |
| Decorated classes (`@dataclass`)          | Partial | As for functions: the decorator is called if it is known, otherwise `Unknown`. |
| Aliased instances (`b = a; b.x = 1`)      | Yes     | Two names for one object are two references to it, so they change together. A value that may be either of two objects stands for any object of the class: writing through it makes the attribute `Unknown` on every object of the class. |
| Attributes every object has (`__dict__`, `__class__`) | Partial | Any `__name__` attribute not defined by the class is `Unknown`. |
| `__getattr__`, `__getattribute__`         | Yes     | A class that defines or inherits one is opaque.                    |
| `__setattr__`, properties, descriptors    | Partial | Assigning an attribute that may go through one of these forgets the object, and so does reading one whose class value is not known. A class value that is not known but that the class body only names (`server_version = __sqlite_version__`: a name, an attribute of one, a literal or a tuple of those, and nothing else binding it there) is not taken to be one: it was there already, not made for the class. |
| `__new__`, a metaclass, `__init_subclass__` | Partial | A metaclass of the project whose only base from outside it is `type` is followed where the class statement calls it: its `__new__` (with `type.__new__`, or `super().__new__`, giving the class being made) and `__init__`, and what they give the class it has; calling the class then makes an object of it, unless the metaclass defines `__call__`; what the metaclass defines, the class has; the metaclass's other methods may run at any time. Otherwise calling such a class gives `Unknown`, and nothing is required of it when it is passed as a callback; a class whose base has `__init_subclass__` is opaque. |
| An attribute set on only some paths       | Yes     | May or may not be there: reading it is `Unknown`, and `hasattr` does not fold. |
| `self.__name`                             | Yes     | Private to the class it is written in, as Python mangles it.       |
| Classes changed from outside              | Partial | A class given an attribute after it is created is opaque from then on, and so are its subclasses. One handed to code that is not followed, or whose `__bases__` is assigned, is not relied on for anything. |
| Objects that refer to themselves          | Yes     | `self.parent = self`, a list that contains itself, two objects that refer to each other: a reference is followed like any other. When shown, the reference back is the object without its attributes. |
| Class body names                          | Yes     | Not visible from methods, as in Python.                            |

## Values and collections

| Feature                                   | Status  | Notes                                                              |
| ----------------------------------------- | ------- | ------------------------------------------------------------------ |
| Literal values as types                   | Yes     | Arithmetic, comparison and string concatenation fold. A string value longer than 4,096 characters is `str`. |
| Union types                               | Yes     | Two literals of one kind widen: `Literal[1] \| Literal[2]` is `int`. Not the keys of a dict that `**kwargs` makes, or that two paths' dicts of named keys join to: up to eight stay named. A type that grows beyond 1,000 nodes becomes `Unknown`. |
| Tuples                                    | Yes     | Per element: indexing, unpacking and `len` are exact.              |
| Lists, sets, dicts                        | Partial | The join of what is put in; no lengths, no per-key dict types. A key that is none of those a dict names, or one of a dict that holds nothing, is not there: `get` gives the default. |
| Removing or replacing elements            | Partial | After `pop`, `remove` or `discard`, what is left is of the one kind there was, if anything is; of several kinds, a whole kind may be gone, so the element type is `Unknown`. Replacing an element keeps the type when there is one kind. `clear()` empties it, and a loop over an empty collection does not run. Since lengths are not known, what the elements of a list, set or dict lack, where it is handed to code that uses them, is a warning: it may hold none. Not for one written out there with an element (`f([Plain()])`). |
| Collection methods                        | Partial | The common ones. An unknown method resets the element type.        |
| Mutation through an alias or a callee     | Yes     | Collections are held by reference, as instances are. When it is not known which collection is changed, the elements of every collection of that kind it may be become `Unknown`. |
| Executing loops with known bounds         | No      | Planned as an opt-in CLI flag with a step budget.                  |

## Narrowing

| Test                                        | Status  | Notes                                                |
| ------------------------------------------- | ------- | ---------------------------------------------------- |
| `x is None`, `x is not None`, `x == None`   | Yes     |                                                      |
| Truthiness (`if x:`)                        | Partial | Rules out `None` only.                               |
| `not`, `and`, `or`                          | Yes     |                                                      |
| `hasattr(x, "name")`, `callable(x)`          | Yes     | The name must be a string literal.                   |
| `isinstance(x, C)`                          | Partial | One project class, subclasses included, or a tuple of them. A value that is one of several objects, none declared, when the answer is the same for each. `inspect.isclass(x)` likewise. |
| Early `return` / `raise`                    | Yes     |                                                      |
| A use `None` could not survive (`x.attr`, `x[0]`, `x + 1`, `len(x)`) | Yes | From there on `x` is not `None`: had it been, the path would have ended. |
| Attributes and items (`if self.x is None`)  | No      | Only plain names narrow.                             |
| `type(x) is C`, `x == 1`, `in`              | No      |                                                      |
| `assert`                                    | Yes     | As `if`.                                             |

## Modules and builtins

| Feature                           | Status  | Notes                                                         |
| --------------------------------- | ------- | ------------------------------------------------------------- |
| Imports between the files being checked | Yes | `import a.b`, `from a import b`, relative imports, `import *` and `as`. A module runs the first time it is imported, as in Python. |
| Files that do not import each other | Yes | Checking them together is not running them in sequence: what one file does to a module's state is forgotten before the next file is checked. |
| Module names                      | Partial | From paths: a file's name starts at the nearest ancestor directory without an `__init__.py`. No configuration for other layouts. A name two files share is not resolved. |
| Calling into another module       | Yes     | The function runs in its own module's scope; errors point back into its file. |
| Module objects (`import a; a.x`)  | Yes     | Attributes are the module's variables and submodules. One a module of the project certainly does not have is an error; see Checks. |
| Import cycles                     | Partial | The second module sees what the first has defined so far, as in Python. The order modules run in is replayed for `import::circular`, from what each certainly does at its top level; an import inside a function, `if` or `try` is not replayed. |
| Imports inside a function or class        | Partial | Use the module if it has already run; otherwise `Unknown`. |
| `__all__`                         | No      | `import *` takes every name not starting with an underscore. |
| Standard library and typeshed     | Partial | Typeshed's standard library stubs are built into the binary (`crates/tycheck/typeshed/`, pinned at a commit). A module of the standard library is known to be one, and which names it has is read from its stub; a name its stub lacks is a warning. Its functions and classes are values: a call is checked against every signature the stub gives (overloads, and definitions for other versions), and gets a warning only if none takes it, or each declares an argument it certainly does not fit. Its variables are what the stub declares them to be (`sep: str`; `T` for `Final[T]`), or the literal a constant is given there (`INFO: Final = 20`), taken on trust; not `typing`'s, which are forms annotations read by name, nor a type alias. A parameter's type alias is followed to what it stands for; a protocol rules out `None` when it asks for a member `None` does not have. A parameter declared with a type variable takes anything. Which versions of Python have a module is read from typeshed's `VERSIONS`, for `import::missing-module`. A parameter passed where every signature declares `Iterable` or `Callable` must be that, as a requirement that rests on the stub. What a function returns is its declared type when every signature agrees. Calling a class without a metaclass makes an object of it, and a class named in a declared type gives one; what it has is what its stub and those of the classes it inherits from list (methods, called as written and checked like functions; declared attributes and properties, of their declared types; `Self`), and a name none of them has is a warning, as it is for a string, number, list, dict, set or tuple. Not for an abstract class or protocol, one with a metaclass or a base not described, one with `__getattr__`, a name some object in the project is given or `hasattr` tests for, a `bool` not written out (a comparison), nor an object a stub declares to be of a class its own module has subclasses of (`ast.AST`), until `isinstance` narrows it to a stub class. A generic class's type variables are followed from a declared type (`MappingProxyType[str, Parameter]`) through the bases that bind them to what methods and properties declare; looping over an object of a stub class gives what its `__iter__` (and the iterator's `__next__`) declares, and indexing one what its `__getitem__` declares, when it has one signature. Overloads that return the same class with different type arguments give the class. A union a stub declares is handed to a function that needs a name only with a warning when each of its stub classes lacks it. Not read: a class's type arguments from the arguments that make it (`deque([1])`), a type variable's default, or a type variable of a function (`AnyStr`), which is `Unknown`. |
| Builtin functions                 | Partial | `reveal_type`, `hasattr`, `getattr` (with a default too), `isinstance`, `callable`, `len`, `type`, `super`, and the ones that hand back their argument's elements: `list`, `set`, `frozenset`, `tuple`, `sorted`, `reversed`, `iter`, `enumerate`, `zip`, `min`, `max`, `next`, `map`, `filter`. `map`, `filter` and `key=` call the function they are given with the elements. The rest are `Unknown`, and forget what they are passed unless known not to change or keep it. |
| Methods of builtin types          | Partial | List, set, dict and tuple methods only.                       |
| `.pyi` stubs                      | Partial | The standard library's, for the names they define. Not a project's own `.pyi` files, nor stubs installed in the project's environment. |

## Tooling

| Feature                                       | Status | Notes                                         |
| --------------------------------------------- | ------ | --------------------------------------------- |
| `check` with full, concise and JSON output    | Yes    |                                               |
| `signatures` with text and JSON output        | Yes    |                                               |
| Tests checked against real Python             | Partial | Single-file fixtures only; see Known hazards. |
| Why a constraint exists (the line that reads) | No     |                                               |
| `.pyi` stub output                            | No     |                                               |
| Suppression comments (`# type: ignore`)       | No     |                                               |
| Python 2 code                                 | Partial | A file that does not parse as Python 3 is parsed as Python 2 (`crates/ruff_python_parser`, Ruff's parser forked with a Python 2 mode), into the Python 3 code that does the same: `print` and `exec` statements, backticks, `raise E, V`, `except E, e:`, tuple parameters, `<>`, `0777`, `10L`, `ur""`, `f(x for x in y,)`, `True` and `False` as names, `async` as a name, tabs; a list comprehension's variable is bound around it, and `__metaclass__` sets the metaclass. A file with `except Error, e:`, the second name written as a variable, is parsed as Python 2 too. A Python 2 file and the other modules of its package directory are Python 2; in them, implicit relative imports are followed and nothing resting on typeshed is said. A Latin-1 file is read by its coding declaration. Not modelled: Python 2's semantics and standard library (see What to work on next). No Python 2 interpreter checks the fixtures, which are not run. |
| Baseline (report only new diagnostics)        | No     |                                               |
| Output cap and `explain <code>`               | No     |                                               |
| Configuration file                            | No     |                                               |
| LSP server, MCP server                        | No     |                                               |
| Bounded work                                  | Yes    | Each function definition, call and module-level statement has a budget of statements to infer. When it runs out, that piece of work is abandoned and what it would have told us is `Unknown`. A call from code not itself followed for a call gets 10,000, of which each call inside it costs 100. Calls are followed 32 deep, a function inside itself at most eight times, and not at all when handed just what a run of it that has not returned was. |
| Caching, parallel checking                    | No     |                                               |
