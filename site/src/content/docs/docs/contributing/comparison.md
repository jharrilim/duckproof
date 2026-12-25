---
title: "Beside ruff and pyright"
description: "The injected mistakes given to ruff and pyright too, and what pyright reports on code that works."
---

## Real errors, and what each catches

The standard here is a real error: one that makes a program crash or misbehave. Mistakes are
planted one at a time in toolz and in peewee (`peewee.py`), and each is kept only if it makes the
project's own tests fail; the total in each row counts those. A tool catches one only by reporting
that error: something it did not report on the unchanged project, which was checked, report by
report, to be about the planted mistake (the misspelled name, the missing or extra argument, `None`
or swapped arguments that cannot be used so). Every credited report passed: none is a false alarm
that happened to appear. What a tool reports elsewhere, true or not, earns it nothing here.

duckproof is counted by its errors only, which it gives where it proves the code fails. Its
warnings are left out. pyright is counted by its errors. ruff is counted by findings that report a
failure, an undefined name or code that does not compile: three of its new findings were an unused
variable, an unused import and a formatting hint, left behind by a dropped argument, which say
nothing of what fails (`RUFF_FAILURES` in `table.py`). Measured on
2026-12-25 with duckproof at `fdaf578`, pyright 1.1.414 and ruff 0.16.9 (default settings, through
`uvx`), toolz 1.2.0 with the tests its wheel ships, and peewee's repository with its 1,923 tests on
SQLite.

toolz and peewee together, 487 real errors of 557 mistakes made:

| error (total) | duckproof | pyright | ruff |
| --- | --- | --- | --- |
| misspell an attribute read (self) (58) | 49 (84%) | 56 (97%) | 0 (0%) |
| rename a function where it is defined (55) | 35 (64%) | 36 (65%) | 25 (45%) |
| misspell an attribute read (other) (54) | 27 (50%) | 31 (57%) | 0 (0%) |
| pass one argument too many (54) | 52 (96%) | 51 (94%) | 0 (0%) |
| drop a required argument (53) | 50 (94%) | 50 (94%) | 0 (0%) |
| misspell an attribute read (imported name) (51) | 48 (94%) | 51 (100%) | 0 (0%) |
| swap the first two arguments (50) | 4 (8%) | 2 (4%) | 0 (0%) |
| misspell an attribute where `__init__` sets it (46) | 25 (54%) | 32 (70%) | 0 (0%) |
| pass `None` for the first argument (42) | 14 (33%) | 0 (0%) | 0 (0%) |
| misspell a keyword argument (24) | 23 (96%) | 24 (100%) | 0 (0%) |
| **all** (487) | 327 (67%) | 333 (68%) | 25 (5%) |

The two do not catch the same ones: 301 are caught by both, 26 by duckproof alone (18 of them `None`
or swapped arguments), 32 by pyright alone (25 of them misspelled attributes), and 128 by neither.
Together they catch 359 (74%).

Where duckproof falls short: misspelled attributes (149 of 209 against pyright's 170), above all where
`__init__` sets them, and `None` or swapped arguments, of which it catches 18 of 92 (pyright 2). Most of
what is still missed cannot be worked out from the code: what each miss rests on is in
[What to work on next](../next/). At `ef47a16`, before an attribute nothing sets was an error
(`type::unset-attribute`), it caught 198 of the 487, 31 of the attributes among them.

toolz, 249 of 263:

| error (total) | duckproof | pyright | ruff |
| --- | --- | --- | --- |
| drop a required argument (30) | 27 (90%) | 27 (90%) | 0 (0%) |
| misspell an attribute read (other) (30) | 20 (67%) | 23 (77%) | 0 (0%) |
| misspell an attribute read (self) (30) | 27 (90%) | 30 (100%) | 0 (0%) |
| misspell an attribute read (imported name) (29) | 29 (100%) | 29 (100%) | 0 (0%) |
| swap the first two arguments (29) | 4 (14%) | 0 (0%) | 0 (0%) |
| pass one argument too many (28) | 26 (93%) | 25 (89%) | 0 (0%) |
| rename a function where it is defined (28) | 26 (93%) | 25 (89%) | 22 (79%) |
| pass `None` for the first argument (24) | 9 (38%) | 0 (0%) | 0 (0%) |
| misspell an attribute where `__init__` sets it (18) | 9 (50%) | 12 (67%) | 0 (0%) |
| misspell a keyword argument (3) | 3 (100%) | 3 (100%) | 0 (0%) |
| **all** (249) | 180 (72%) | 174 (70%) | 22 (9%) |

peewee, 238 of 294:

| error (total) | duckproof | pyright | ruff |
| --- | --- | --- | --- |
| misspell an attribute read (self) (28) | 22 (79%) | 26 (93%) | 0 (0%) |
| misspell an attribute where `__init__` sets it (28) | 16 (57%) | 20 (71%) | 0 (0%) |
| rename a function where it is defined (27) | 9 (33%) | 11 (41%) | 3 (11%) |
| pass one argument too many (26) | 26 (100%) | 26 (100%) | 0 (0%) |
| misspell an attribute read (other) (24) | 7 (29%) | 8 (33%) | 0 (0%) |
| drop a required argument (23) | 23 (100%) | 23 (100%) | 0 (0%) |
| misspell an attribute read (imported name) (22) | 19 (86%) | 22 (100%) | 0 (0%) |
| misspell a keyword argument (21) | 20 (95%) | 21 (100%) | 0 (0%) |
| swap the first two arguments (21) | 0 (0%) | 2 (10%) | 0 (0%) |
| pass `None` for the first argument (18) | 5 (28%) | 0 (0%) | 0 (0%) |
| **all** (238) | 147 (62%) | 159 (67%) | 3 (1%) |

To make them again (`--shard I/N` runs N copies at once, each making every Nth mistake; peewee's
tests take about 17 seconds, so a run without shards takes hours):

```bash
for i in 0 1 2 3; do
  uv run --no-project python -I scripts/mutation/mutate.py <copy$i>/toolz target/release/duckproof \
    --tests <copy$i> --tools --shard $i/4 > toolz-$i.jsonl &
done; wait
for i in 0 1 2 3; do
  uv run --no-project python -I scripts/mutation/mutate.py <peewee$i>/peewee.py target/release/duckproof \
    --unittest <peewee$i> --tools --shard $i/4 > peewee-$i.jsonl &
done; wait
cat toolz-*.jsonl > toolz.jsonl; cat peewee-*.jsonl > peewee.jsonl
python3 scripts/mutation/table.py toolz.jsonl:1 peewee.jsonl:1
```

`:1` is how many warnings duckproof gives the unchanged project. It matters only with
`--with-warnings`, which also counts duckproof's new warnings.

## False alarms on code that works

How often is a tool wrong when it reports an error? All three were given 44 PyPI packages that duckproof
had never been run on, with their dependencies installed, on 2026-12-25. The list was fixed before any
tool ran on it. An error is right if the code does fail there when it is run, also where a test makes it
fail on purpose, and wrong if not.

| | errors | judged | right | wrong |
| --- | --- | --- | --- | --- |
| duckproof (`c58d116`) | 143 | all 143 | 68 | 75 (52%) |
| ruff, rules that report a failure | 257 | all 257 | 37 | 220 (86%) |
| pyright 1.1.414 | 71,704 | 140 at random | 0 | 140 (100%) |

With none right in 140, the true share of pyright's that is right could be anything up to about 2%. It
did not finish pandas or pycparser in 25 minutes each, so they are not in its count. Imports it could not
resolve are left out.

Only errors are counted. duckproof also gave about 6,400 warnings and lints on these packages, which
nobody has checked.

This counts only whether code fails. Many of pyright's errors say something true that does no harm,
such as a method whose signature differs from its base class's.

ruff (F821, F822 and F823, for Python 3.13) is wrong mostly about names the file does get, by an `import *`
or by code that writes into the module, and about names that only Windows has.

55 of duckproof's 75 have one cause: a variable called `super` in one function of matplotlib's
`_mathtext.py`, which spoiled `super()` in the rest of the file. The other causes are smaller:

- the `else` of a `try`, taken for a path that always runs;
- a package's class that has the name of its submodule;
- names in a branch no run gets to;
- `__call__` listed in `__slots__`.

All but one of the 75 are fixed since, and undefined names that one line in ReportLab used to hide are
reported. On the same packages duckproof now reports 108 errors, 105 of them right, but that says little:
the fixes were made by looking at these packages. Expect code it has never seen to do worse.

The packages: matplotlib, pandas, scikit-learn, statsmodels, gensim, mpmath, pyparsing, lark, pycparser,
cffi, PyYAML, PyJWT, passlib, oauthlib, gevent, eventlet, amqp, pika, kazoo, elasticsearch, moto, stripe,
slack-sdk, google-auth, azure-core, msal, sentry-sdk, opentelemetry-sdk, loguru, structlog, mongoengine,
PyMySQL, plotly, altair, nbconvert, jupyter-client, MkDocs, pdfminer.six, reportlab, python-docx, nox,
fire, Django REST framework and feedparser.

### Are they the same errors?

Mostly. Of duckproof's 108 errors there now, 97 are on a line where pyright gives an error too. On the 44
packages before, it is 32 of 38, and on the 44 of the corpus, 41 of 48 (toolz, whose one error is a real bug,
and Ansible, which is Python 2, left out). So in released code duckproof's use is the short list, not what is on it: of the 24
others, ruff, mypy or pylint report 8, all broken `%` formats, wrong calls or a missing name; most of the rest fail on purpose.
[What it finds](../../what-it-finds/) has the two that don't.

Planted mistakes differ, since nobody has run them yet. Of the 26 that duckproof catches and pyright does
not, mypy 2 (with and without `--check-untyped-defs`), pylint and ruff were given each on 2026-12-25, and what they
said beside the unchanged project compared. They report two: pylint both, ruff one, mypy one. The other 24 are duckproof's alone.

### Earlier measurements

Each was followed by fixes, so each says how duckproof did on code it had not been mended for:

| Packages | duckproof | errors | wrong |
| --- | --- | --- | --- |
| the 44 of the corpus, which it is worked on with | `8fda085` | 72 | 24 (33%) |
| 44 it had never seen | `420caa3` | 268 | 237 (88%) |
| 44 more it had never seen (the table above) | `c58d116` | 143 | 75 (52%) |

On the first set ruff was wrong in 59 of 72, and pyright in 138 of 140 taken at random.

## The first comparison

The same mistakes, given to ruff 0.17.6 (default rules) and pyright 1.1.414 (default settings),
both run through `uvx` by `mutate.py --tools`. A tool catches a mistake if it reports
something it did not report on the unchanged project.

The mutation tables below are from the first comparison, made on 2026-11-30, and are kept for
what they say about the checker as it was then. duckproof catches far more now (above).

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

| Project        | pyright errors | False alarm | Fair complaint, cannot fail | Guarded (other version, optional dependency) | Missing dependency | Test doing it on purpose | Real bug   | duckproof findings (2026-12-25) |
| -------------- | -------------- | ----------- | --------------------------- | -------------------------------------------- | ------------------ | ------------------------ | ---------- | -------------- |
| toolz          | 223            | 193         | 9                           | 9                                            | 7                  | 4                        | 1          | 1 error, a real bug; 1 warning, cannot fail |
| Flask 0.12     | 108            | 78          | 6                           | 14                                           | 0                  | 0                        | 10 (2 bugs) | 0             |
| peewee.py      | 246            | 192         | 30                          | 15                                           | 6                  | 0                        | 3          | 1 warning, a real bug |
| bottle.py 0.12 | 147            | 82          | 10                          | 23                                           | 26                 | 0                        | 6          | 4 warnings: 3 real bugs, 1 cannot fail |
| Django app     | 71             | 0           | 0                           | 0                                            | 71                 | 0                        | 0          | 0              |
| **All**        | 795            | 545 (69%)   | 55                          | 61                                           | 110                | 4                        | 20 errors, 12 bugs (2.5%) | 1 error and 6 warnings: 5 real bugs |

When this was first measured, duckproof reported nothing on any of the five. Checked again
on 2026-12-25 (toolz 1.2.0, peewee 4.5.4, bottle 0.12.25, Flask 0.12.5 and the Django app), it reports one
error and six warnings:

- five real bugs, each one of the 12 below: the error is `NestedCurried.__reduce__` in toolz, and the
  warnings are `import cgi`, `key` in `ConfigDict.load_dict` and the reloader's `finally` in bottle.py,
  and `constructor` in peewee's `_normalize_join`;
- one that cannot fail, on the line after that `finally`'s `os.path.exists(lockfile)`: with `None`, the
  line before has raised already;
- another that cannot fail, in toolz's `expand_sig`: `num_pos_args(sigspec)` is given what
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
| bottle: the reloader's `finally` calls `os.path.exists(None)` | `mkstemp` fails; the real error is hidden | Found: a warning (`type::annotation`). |
| Flask: `get_root_path` passes `mod.__file__` to `abspath` | the package is a namespace package, so `__file__` is `None`: `TypeError` (ran) | `ModuleType.__file__` is `str \| None` in the stubs. |
| Flask: `htmlsafe_dumps` calls `str.replace` on what `dumps` returns | `encoding=` is given, so `dumps` returns bytes: `TypeError` (ran) | A return type that depends on an argument. |
| peewee: `sqlite3.Binary`, `mysql.Binary` when the driver is `None` | a `BlobField` model without a driver installed crashes at class definition (ran, MySQL) | A module bound to `None` on the `ImportError` path. |
| peewee: `_normalize_join` reads `constructor` that no branch set | joining a function alias with `on=`: `UnboundLocalError` (ran) | Found: a warning (`name::maybe-unbound`). |
| toolz: `NestedCurried.__reduce__` returns `GlobalCurried.NestedCurried` | pickling an instance; the test that would do it is commented out | Found: an error (`type::unset-attribute`). |

What this shows:
- duckproof's difference is precision, measured now and not assumed. About 1 in 40 of pyright's errors on this code is a real bug, so a reader has to sort 66 errors to find each one. duckproof reports seven findings on the same code, five of them real bugs.
- duckproof still misses most of the real bugs: it finds 5 of the 12 pyright found here. When
  this was first measured it found none, and eight of them were of three kinds it could report
  within its two tiers (as an error when the failing path is proven, and as a warning when it
  rests on stubs):
  - a local read before it is assigned, on some path: both are now found;
  - a module missing in the target Python version: now found;
  - `None` reaching a function that cannot take it: one, in bottle's reloader.
- Pyright's own setup moves its count a lot. Run from inside the package, as the mutation runs do, toolz gives 123 errors and not 223, because the tests' `import toolz` does not resolve and the calls in them go unchecked.
