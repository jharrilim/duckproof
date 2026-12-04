---
title: "Does it catch mistakes?"
description: "Mistakes injected into real projects one at a time, and how many the checker reports."
---

The [yardsticks](../yardsticks/) show the checker is quiet on working code. This one asks the other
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
`quick` checks peewee's 68 (see [What neither duckproof nor pyright catches](../history/the-68/#what-neither-duckproof-nor-pyright-catches)) with its tests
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
The tables in [Beside ruff and pyright](../comparison/) were measured before these changes.

## Does a changed signature give a mistake away?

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
