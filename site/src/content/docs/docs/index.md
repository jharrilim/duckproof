---
title: Overview
description: Find the Python that will crash. duckproof follows your code, annotated or not, and reports the lines that fail.
---

duckproof finds the Python that will crash: it follows your code, annotated or not, and reports the
lines that fail. When a Python function has no annotations,
pyright and mypy accept anything passed to it. duckproof works out what each function needs from
its arguments and reports the calls that don't fit. An error means Python will raise; a warning
means it might.

duckproof runs beside pyright, not instead of it. Of 487 mistakes planted in two untyped projects,
duckproof reports 327 as errors and pyright 333, but not the same ones: together they catch 359
([how it was measured](contributing/comparison/)). duckproof is built on the ideas explored in [duckstruct](https://github.com/jharrilim/duckstruct):

- **Duck constraints.** An unannotated parameter is not `Any`. The checker infers what the
  function body needs from it and checks every call against that requirement.
- **Values are types.** The type of `1` is `Literal[1]`, not `int`. Inference doubles as partial
  evaluation: operators fold, and a call re-evaluates the callee with its argument types, so
  results stay as precise as the inputs.
- **Constraints follow control flow.** Only what every completing path reads is required. An
  attribute read on some paths is optional (`Protocol[x, y?]`), a path that handles `None` makes
  `None` acceptable (`None | Protocol[x]`), and `hasattr` / `isinstance` checks guard the reads
  behind them.
- **Unknown is not an error.** Anything the checker does not model yet is `Unknown` and is
  compatible with everything, so it only reports what it can prove.

```python
class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y

class Flat:
    def __init__(self, x):
        self.x = x

def slope(coords):
    return coords.x / coords.y

reveal_type(slope)                # (coords: Protocol[x, y]) -> Unknown
reveal_type(slope(Point(10, 2)))  # Literal[5.0]
slope(Flat(10))                   # error: `Flat` cannot be passed as `coords`: missing attribute `y`
```

## Where to go next

- [Install](install/) duckproof, then see [Usage](usage/) to run it on a project.
- [Errors and lints](errors-and-warnings/): what each kind of finding claims.
- [Signatures](signatures/): see what every function expects without reading its body.
- [How it works](checks/calls/): what is followed and checked, one area at a time.
- Reference: the [command line](reference/cli/), every [diagnostic](reference/diagnostics/), and
  how to read [signatures](reference/signatures/).

duckproof is meant to run beside a checker that reads annotations, such as pyright, not instead
of it. It catches what no annotation can tell those checkers: the wrong thing passed to an
untyped function. [Coverage](coverage/)
records what it follows and checks, and what it does not.
