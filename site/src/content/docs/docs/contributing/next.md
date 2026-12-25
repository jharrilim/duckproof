---
title: "What to work on next"
description: "What is still missed and why, what is open, and what was tried and settled."
---

As of 2026-12-25. What was tried round by round, with the scores and what failed, is in
[`scripts/loop/log.md`](https://github.com/jharrilim/duckproof/blob/dev/scripts/loop/log.md). Read its
"Already settled" before starting on anything here, and bring both up to date after.

## What is still missed

Of the [487 real errors](../comparison/#real-errors-and-what-each-catches) planted in toolz and peewee,
160 are not reported as errors. Most were gone through one by one, and little of it can be worked out from
the code:

| Missed | Count | Why |
| ------ | ----- | --- |
| First two arguments swapped | 46 | Most hand on what only the caller knows, or give a wrong answer and raise nothing, which is no error here. About 20 get the `type::swapped-arguments` warning. |
| `None` for the first argument | 28 | As above. |
| Attribute read misspelled | 39 | 7 can be proven (below). The rest are caught by a `try`, rest on stubs only, or are read from an object that may be given any name or that only the caller knows. |
| Attribute misspelled where `__init__` sets it | 21 | About 12 depend on which method runs first. Most others are names set on objects not known, or from `**kwargs`. |
| Function renamed where it is defined | 20 | None can be proven: a parent has the name, nothing calls it, or it fails for some classes or callers only. |
| The rest | 6 | Not sorted. |

The 7 reads that can be proven: `sqlite3` in peewee, chosen between an optional package and the standard
one (3); `OP.EQ` in peewee, forgotten at a call that is not followed (1); and in toolz an attribute of a
`dict` subclass, a method of `obj.__dict__`, and an error made a warning by an argument that has nothing to
do with it (1 each).

More rules picked from what these two projects miss are not likely to help other code: over the last
rounds both went up by 6, and boltons, held out, stayed where it was.

## What is open

In no order. None of it is started.

| Work | Why |
| ---- | --- |
| Time on large projects | Django's source takes about 30 seconds and Ansible 14 (see [Where they stand](../yardsticks/#where-they-stand)). What is known of where it goes, and what did not help, is in [Performance](../performance/). |
| Types of installed packages | Only typeshed's standard library stubs are read. Stubs and typed packages in the project's environment (PEP 561) are not, so a class that inherits from a framework may have anything. |
| Statements not modelled | `except*`, which none of the 80 projects uses, and a starred or nested target in a `with` (see [What is not modelled](../../checks/not-modelled/)). What `async for` goes through is not known. |
| Operators where neither side is known | `a + b` with two parameters requires nothing of either, since either may answer. A call whose arguments are known is followed, and an error there. |
| Python 2's own semantics | A branch only Python 3 takes is followed, `/` divides as Python 3 does, and nothing resting on typeshed is said of its standard library. |

## Settled: not to be done again

- **Learning the types of parameters from the calls in the project.** A call whose arguments are known is
  followed already, and in the rest the call does not say either.
- **A larger allowance for following calls.** Ten times as much changed 4 of peewee's misses, two for the
  better and two for the worse.
- **Reporting every value that may be `None`.** It found no bugs and 10 false errors (see
  [Values that may be `None`](../history/unbound-none-stubs/#values-that-may-be-none)).
- **Reporting swapped arguments as errors by their names.** An error only where the call is proven to
  fail; the names alone give a warning.
