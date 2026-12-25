---
title: Control flow
description: How branches, conditions and loops are inferred.
---

Each branch of an `if`, conditional expression, `and` / `or`, or loop is inferred on its own copy
of the path state (`Scope`), and the copies are joined where the paths meet, so a variable bound
differently on two paths gets a union type. A condition whose value is known selects its branch
instead, which is what makes calls precise: `x_or_zero(None)` below is `Literal[0]`.

```python
def x_or_zero(point):       # (point: None | Protocol[x]) -> Unknown
    if point is None:
        return 0
    return point.x

def describe(shape, verbose):  # (shape: Protocol[y?, x?], verbose: Unknown) -> Unknown
    if verbose:
        return shape.y
    return shape.x
```

A `for` over items known one by one (a tuple, a list, a dict's keys, a `range` with known bounds, up to
64 of them) goes through them in order, as Python does:

```python
total = 0
for n in (1, 2, 3):
    total += n
reveal_type(total)          # Literal[6]
```

Any other loop, `while` included, is inferred as running any number of times, never executed: silent passes join in what
one more iteration produces until the state stops changing, and the reported pass starts from that
state. A loop that has not settled after 8 passes forgets everything it could have changed. A
function defined in a loop, or by a call made in one, is the same function on every pass, closing
over the same variables, so such a loop settles too; a class made there is the same class on every
pass. An object made in a loop is, where the passes are joined, the one the same expression made
in the first pass, which stands for each of them, and for nothing made elsewhere: what is done to
the dicts one line makes leaves alone those another line makes.
