---
title: "Beside ruff and pyright"
description: "The injected mistakes given to ruff and pyright too, and what pyright reports on code that works."
---

The same mistakes, given to ruff 0.17.6 (default rules) and pyright 1.1.414 (default settings),
both run through `uvx` by `mutate.py --tools`. A tool catches a mistake if it reports
something it did not report on the unchanged project.

The mutation tables below are from the first comparison, made on 2026-11-30. duckproof has
caught more since; the current counts, against pyright and ruff, are in
[the yardsticks](../yardsticks/).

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

## What pyright reports on code that works

The catches above count only what is new after a mistake. Someone without an unchanged
copy to compare against, such as an agent working in the code, sees everything. So every
error pyright 1.1.414 reports on the unchanged yardsticks was sorted by hand, by reading
the code. That is 795 errors in all. Pyright was set up as a user would set it up:
- it runs from the project root, so the project's own imports resolve;
- for Flask, it uses a Python 3.9 environment with Flask's dependencies installed.

Every error put down as a bug was then run.

| Project        | pyright errors | False alarm | Fair complaint, cannot fail | Guarded (other version, optional dependency) | Missing dependency | Test doing it on purpose | Real bug   | duckproof findings (2026-12-09) |
| -------------- | -------------- | ----------- | --------------------------- | -------------------------------------------- | ------------------ | ------------------------ | ---------- | -------------- |
| toolz          | 223            | 193         | 9                           | 9                                            | 7                  | 4                        | 1          | 1 warning, cannot fail |
| Flask 0.12     | 108            | 78          | 6                           | 14                                           | 0                  | 0                        | 10 (2 bugs) | 0             |
| peewee.py      | 246            | 192         | 30                          | 15                                           | 6                  | 0                        | 3          | 1 warning, a real bug |
| bottle.py 0.12 | 147            | 82          | 10                          | 23                                           | 26                 | 0                        | 6          | 2 warnings, both real bugs |
| Django app     | 71             | 0           | 0                           | 0                                            | 71                 | 0                        | 0          | 0              |
| **All**        | 795            | 545 (69%)   | 55                          | 61                                           | 110                | 4                        | 20 errors, 12 bugs (2.5%) | 4 warnings, 3 real bugs |

When this was first measured, duckproof reported nothing on any of the five. Checked again
on 2026-12-09, it reports no errors and four warnings, on the same code pyright was given:

- three real bugs, each one of the 12 below: `import cgi` and `key` in `ConfigDict.load_dict`
  in bottle.py, and `constructor` in peewee's `_normalize_join`;
- one that cannot fail, in toolz's `expand_sig`: `num_pos_args(sigspec)` is given what
  `signature_or_spec` returns, `inspect.Signature | None`, but `expand_sig` is only given
  toolz's own lambdas, whose signature can always be read, so `None` never reaches it.

Most of pyright's false alarms come from a few patterns, each repeated many times:
- decorators it cannot see through: toolz's `curry` and `memoize`, peewee's `Node.copy` (about 30), and peewee's `database_required`;
- descriptors: toolz's `instanceproperty`, and bottle's `cached_property` and `DictProperty`;
- types guessed from defaults: a sentinel string, `body=''`, `()`;
- attributes set by metaclasses or mixins, or on function objects;
- `None` that the code has ruled out in ways it does not follow: `hasattr`, context-local stacks, correlated arguments.

The 12 bugs are all real. The ones marked "ran" were reproduced by running them; the rest were read only.

| Bug | Fails when | How duckproof could find it |
| --- | --- | --- |
| bottle: `import cgi` at the top of the module | on Python 3.13, `import bottle` fails (ran) | Found: a warning (`import::missing-module`), from typeshed's `VERSIONS` file. |
| bottle: `_ImportRedirect` has only `find_module` | on 3.12 and later, `bottle.ext.*` imports fail (ran) | Out of reach. |
| bottle: `expires` passes `parse_date(x)` to `utcfromtimestamp` | the `Expires` header is missing or unparseable: `TypeError` (ran) | A project function that returns `None` on some paths, passed to a standard library function. |
| bottle: `ConfigDict.load_dict` reads `key` before the loop binds it | `load_dict([...])` raises `UnboundLocalError` (ran) | Found: a warning (`name::maybe-unbound`). |
| bottle: `http_date` calls `.utctimetuple()` on a `date` | `response.expires = date.today()`: `AttributeError` (ran) | A method missing on one arm of an `isinstance` union, from stubs. |
| bottle: the reloader's `finally` calls `os.path.exists(None)` | `mkstemp` fails; the real error is hidden | `None` passed to a standard library function. |
| Flask: `get_root_path` passes `mod.__file__` to `abspath` | the package is a namespace package, so `__file__` is `None`: `TypeError` (ran) | `ModuleType.__file__` is `str \| None` in the stubs. |
| Flask: `htmlsafe_dumps` calls `str.replace` on what `dumps` returns | `encoding=` is given, so `dumps` returns bytes: `TypeError` (ran) | A return type that depends on an argument. |
| peewee: `sqlite3.Binary`, `mysql.Binary` when the driver is `None` | a `BlobField` model without a driver installed crashes at class definition (ran, MySQL) | A module bound to `None` on the `ImportError` path. |
| peewee: `_normalize_join` reads `constructor` that no branch set | joining a function alias with `on=`: `UnboundLocalError` (ran) | Found: a warning (`name::maybe-unbound`). |
| toolz: `NestedCurried.__reduce__` returns `GlobalCurried.NestedCurried` | pickling an instance; the test that would do it is commented out | A misspelled attribute on a `curry` object. |

What this shows:
- duckproof's difference is precision, measured now and not assumed. About 1 in 40 of pyright's errors on this code is a real bug, so a reader has to sort 66 errors to find each one. duckproof reports four warnings on the same code, three of them real bugs.
- duckproof still misses most of the real bugs: it finds 3 of the 12 pyright found here. When
  this was first measured it found none, and eight of them were of three kinds it could report
  within its two tiers (as an error when the failing path is proven, and as a warning when it
  rests on stubs):
  - a local read before it is assigned, on some path: both are now found;
  - a module missing in the target Python version: now found;
  - `None` reaching a function that cannot take it: not yet.
- Pyright's own setup moves its count a lot. Run from inside the package, as the mutation runs do, toolz gives 123 errors and not 223, because the tests' `import toolz` does not resolve and the calls in them go unchecked.
