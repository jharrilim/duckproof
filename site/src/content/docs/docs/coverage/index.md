---
title: "Coverage"
description: "What duckproof models and what it does not, how it measures up on real projects, and what to work on next."
---

What duckproof models today and what it does not. Use these pages to pick what to work on next, and update
the row when a feature lands.

**Status:** `Yes` is modelled. `Partial` is modelled with the limits in the notes. `No` is not
modelled.

Anything not modelled is `Unknown`, which is compatible with everything, so a `No` normally means
a missed check rather than a wrong one. Rows marked **Hazard** are the exceptions: places where
the checker can reason from something false; they are collected under [Known hazards](hazards/).

## The pages

- [Language features](language/): statements, expressions, functions and calls, classes, values
  and collections, narrowing, and modules and builtins.
- [Inference and checks](checking/): how objects are tracked, type annotations, duck
  constraints, every check, and tooling.
- [Yardsticks](yardsticks/): real projects the checker is measured on after each feature.
- [Does it catch mistakes?](mutation/): mistakes injected into real projects, and how many are
  reported.
- [Beside ruff and pyright](comparison/): the same mistakes given to ruff and pyright, and what
  pyright reports on code that works.
- [Known hazards](hazards/): where the checker gave a confidently wrong answer, and what it does
  now.
- History of rounds: each round of work since, with what it caught.
  [Unbound names, None, stubs and imports](history/unbound-none-stubs/),
  [Swapped arguments and unmodelled statements](history/swapped-and-unmodelled/),
  [Mistakes the checker passed over](history/passed-over/),
  [The 68 neither checker catches](history/the-68/),
  [Following a query to its render](history/render/) and
  [Following peewee's models](history/models/).

## What to work on next

Ranked by how many injected mistakes each would catch (see [Does
it catch mistakes?](mutation/)), then by what the yardsticks need.

| # | Work                                              | Why                                                        |
| - | ------------------------------------------------- | ---------------------------------------------------------- |
| 1 | Stubs: the rest of the standard library, and third-party packages | Typeshed's standard library stubs are built in: which names a module has, the signatures of its functions and classes, and what objects of its classes have. Generic classes are followed through the stubs. Next: what toolz's remaining `inspect.Parameter` misspellings are read through, slices (`params[skip:]` is `Unknown`) and a `sigspec` handed in as a parameter; and stubs and typed packages found in the project's environment (PEP 561), which the Django app needs: 50 missed there, every inheriting class being from Django or REST framework. |
| 2 | The bugs already in the yardsticks                 | pyright found 12 real bugs in the unchanged yardsticks, and duckproof found none of them (see [What pyright reports on code that works](comparison/#what-pyright-reports-on-code-that-works)). Eight fall into three kinds. The first, a local read before it is assigned, is done: both such bugs are now found. The second, `None` reaching a function that cannot take it (five), is looked into and not done: each needs something different, and reporting values that may be `None` found no bugs and 10 false errors (see [Values that may be `None`](history/unbound-none-stubs/#values-that-may-be-none)). The third, a standard library module missing in the target version (one), is done: it is found, with three more like it in Django (see [Modules missing in the target version](history/unbound-none-stubs/#modules-missing-in-the-target-version)). |
| 3 | Operators where neither side is known             | `a + b` with two parameters requires nothing of either, since either may answer. |
| 4 | Statements the checker does not model             | Such a statement hands every object it reads to code that is not followed, classes included: one `for` with a nested target that tested `isinstance(x, Blueprint)` left every call through `self` in Flask's `Blueprint` unchecked (see [Nested unpacking](history/swapped-and-unmodelled/#nested-unpacking)). Nested unpacking, `a = b = v`, `assert` and a loop's `else` are now modelled (see [Asserts, chained assignments and loop `else`](history/swapped-and-unmodelled/#asserts-chained-assignments-and-loop-else)). `del o[k]` is modelled too, and a call with unpacking that is not known is now a call of code not followed rather than an unmodelled expression (see [Objects copied through `__dict__`](history/the-68/#objects-copied-through-__dict__)). Unpacking into attributes or items (`self.x, self.y = x, y`) is now modelled too: in an `__init__` it made every instance of the class `Unknown`. A slice assignment (`sys.meta_path[:] = ...`), `del` of a name or an attribute, starred unpacking in an assignment and augmented operators other than `+ - * / %` still are not; and a class only tested against there (`isinstance`) could be spared. |
| 5 | Swapped arguments                                  | A warning when two arguments are each named after the parameter the other is passed as catches 41 of 116 injected (see [Swapped arguments](history/swapped-and-unmodelled/#swapped-arguments)). The rest are mostly values named after nothing in the callee; a function imported inside a function from a module still being imported is not looked at. |
| 6 | Python 2 code                                      | Python 2 is parsed (a fork of Ruff's parser with a Python 2 mode), checked as the Python 3 code that does the same, and its implicit relative imports are followed. On Ansible 1.9.6 every file parses, and the 12 errors outside its pasted-in snippets are all real bugs (see [Ansible 1.9.6](yardsticks/#ansible-196-a-python-2-yardstick)). Left: Python 2's own semantics where they differ (a branch only Python 3 takes is followed, `/` divides as Python 3 does), its standard library (nothing resting on typeshed is said of it), `import a.b` of a sibling package `a`, left unresolved, and Ansible's snippets, pasted into modules as text. |
