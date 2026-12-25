---
title: Overview
description: duckproof is a bug finder for Python. It follows your calls, annotated or not, and gives a short list of lines that will crash.
---

duckproof is a bug finder. It follows your calls with the values they pass, annotated or not, and gives
a short list of lines that fail. When a Python function has no annotations, other checkers accept
anything passed to it. duckproof works out what the function needs from its arguments, so it finds
[what they miss](what-it-finds/): a `None` that can't be used, arguments the wrong way round, a callback
called wrongly, a crash two calls further in.

It is not a type checker, and finding nothing doesn't mean the code is right. An error means the code
fails when it runs that way; a warning means it might.

It is built on the ideas explored in [duckstruct](https://github.com/jharrilim/duckstruct):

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
  compatible with everything, so it only reports what it can follow.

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

- [What it finds](what-it-finds/): the bugs other tools miss, and what duckproof misses.
- [Install](install/) duckproof, then see [Usage](usage/) to run it on a project.
- [Errors and lints](errors-and-warnings/): what each kind of finding claims.
- [Signatures](signatures/): see what every function expects without reading its body.
- [How it works](checks/calls/): what is followed and checked, one area at a time.
- Reference: the [command line](reference/cli/), every [diagnostic](reference/diagnostics/), and
  how to read [signatures](reference/signatures/).

If your code is annotated, run pyright too: it checks that the annotations hold, which duckproof doesn't
try to do. [Coverage](coverage/) records what duckproof follows and checks, and what it does not.
