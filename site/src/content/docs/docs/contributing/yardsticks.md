---
title: "Yardsticks"
description: "Real projects the checker is measured on: toolz, Django, peewee, bottle, Flask, a Django application and Ansible."
---

Real projects, chosen to be unlike each other. Re-measure them after a feature lands:

```bash
cargo run --release -- check <path>
cargo run --release -- signatures <path> --output-format json
```

## Where they stand

Checked on 2026-12-25 at `fdaf578` (Django's time is from after closures were shared), each as `duckproof check TARGET`, once, on a machine with 4 cores. The
sections below were measured when each project was added or last worked on, and their times are older.

| Project | Files | Time | Errors | Warnings |
| ------- | ----- | ---- | ------ | -------- |
| toolz 1.2.0, with its tests | 31 | 1.1 seconds | 1, a real bug | 1, cannot fail |
| peewee 4.5.4, `peewee.py` | 1 | 0.3 seconds | 0 | 1, a real bug |
| peewee 4.5.4, the whole source release | 53 | 2.9 seconds | 1, a real bug | 2 |
| bottle 0.12.25, `bottle.py` | 1 | 0.2 seconds | 0 | 4: 3 real bugs, 1 cannot fail |
| Flask 0.12.5, `flask` | 21 | 0.1 seconds | 0 | 0 |
| The Django app | 44 | 0.1 seconds | 0 | 0 |
| Django 1.10.5 | 849 | 30 seconds | 0 | 28, not sorted |
| Ansible 1.9.6 | 449 | 14 seconds | 168: 14 on 13 real bugs, 154 from its snippets | 93, not sorted |

Django and Ansible take far longer than the sections below say. Those times are from another machine, and
from before much of the checking: what following Django's lazy strings and running its modules early cost,
and what was tried to bring that down, is in [Performance](../performance/).

## toolz: a functional library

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

## Django itself: a stress test

Django 1.10.5's own source, 849 files and about 122,000 lines. It is not something to check for
errors; it shows whether the checker survives a large, dynamic codebase and how long it takes.

| Measure                                   | Result       |
| ----------------------------------------- | ------------ |
| Time                                      | 2.7 seconds  |
| Diagnostics reported                      | 0 errors, 1 warning |

Before the work budget and shared state went in, this crashed, and once the crash was fixed it
took 138 seconds. The second round of hazard fixes took it to 250 seconds before the two causes
described under [Known hazards](../hazards/#found-by-the-second-review) were found, and 3.1 seconds after. Moving objects into a store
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

Later work that followed more code (`try` and `with` bodies, tests, imports by name) took it to
4.3 seconds, peewee's repository to 47.6 and Ansible to 8.5. A round of profiling took them to
2.7, 29.3 and 4.4, with every finding unchanged: see [Performance](../performance/),
which also says what was tried and did not help.

Checking the application below together with Django's source takes 3.6 seconds for 892 files.
Of the application's 35 inheriting classes, 2 stop being opaque (the `AppConfig` subclasses, whose
constructor is then checked against Django's). The models have a metaclass, and the serializers
and views inherit from REST framework, which was not included.

## peewee: classes that call their own methods

[peewee](https://github.com/coleifer/peewee) at `8b492002`, `peewee.py` alone: 9,595 lines, 181
classes, 1,157 functions and no annotations. Ordinary object-oriented code, where methods call
methods on objects the project makes. Its own 1,884 tests run in five seconds, so it is also
the best measure of whether mistakes are caught (see [Mutation runs](../testing/#mutation-runs)). Added after
calls that fail inside the function were reported.

| Measure                                   | Result       |
| ----------------------------------------- | ------------ |
| Diagnostics reported                      | 0 in `peewee.py`; 1 in the whole repository |
| Time                                      | 0.15 seconds |
| Parameters with an inferred constraint    | 917 of 2,549 |
| The same, not counting `self`             | 267 of 1,508 |
| Functions with a known return type        | 444 of 1,157 |

The one diagnostic in the whole repository (102 files, 29 seconds, most of it running its
tests) is real: its analytics
example still calls `Clause`, which `from peewee import *` stopped providing in peewee 3, so
`Report._referrer_clause` raises `NameError` when it runs.

## bottle: a fresh yardstick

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

## Flask: a second fresh yardstick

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
the left of a slice assignment (`sys.meta_path[:] = ...`) was not seen then, and is now.

## Calls that may fail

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

## django-realworld-example-app: a framework application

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

## Ansible 1.9.6: a Python 2 yardstick

[Ansible](https://pypi.org/project/ansible/1.9.6/) 1.9.6, the `ansible` package from its PyPI
sdist: 449 files, about 108,000 lines, Python 2 only. 194 of its files do not parse as Python 3
(Python 3.12's own parser), with `print` statements, `except Error, e:`, octal literals and the
like. No Python 2 interpreter was at hand to run it.

| Measure                       | Result                                                       |
| ----------------------------- | ------------------------------------------------------------ |
| Files that do not parse       | 0 (2 before `\U` in Python 2's `str` was no escape)          |
| Time                          | 4.4 seconds                                                  |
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

The warnings on `rpm_key.py` are a real bug too: `self.json_fail` is never defined. It is an error now,
the 13th bug; and the call in `lxc_container.py` is reported twice, where it is made and where `main()` is
called. Of 9
`maybe-unbound` warnings sampled, 1 is a real bug (`expiry_age` in `cache/memcached.py`, unset
when the timeout is 0) and 8 depend on input (an option with two choices, the output of
`sysctl`).

Before the fixes it led to: 60 warnings resting on Python 3's stubs (`urllib.urlencode`,
`collections.Hashable`, `pipes` removed in 3.13) in files that parse as Python 3 but are of
the Python 2 package, now left alone for the whole package; and 2 false errors on `e` in
`except IndexError, e:`, which Python 3.14 parses as catching a tuple and so read `e` where the
function binds it elsewhere, now parsed as Python 2.
