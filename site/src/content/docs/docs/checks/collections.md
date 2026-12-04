---
title: Collections
description: How tuples, lists, sets and dicts are tracked.
---

A tuple is tracked element by element (`tuple[Literal[1], Literal["a"]]`), so indexing, unpacking
and `len` are exact and an out-of-range index is an error. Lists, sets and dicts are tracked by
the join of everything put into them, and never by length:

```python
names = []                   # list[Never]
names.append("ann")          # list[Literal["ann"]]
names.append("bob")          # list[str]

shapes = [Point(1, 2), Flat(1)]
for shape in shapes:
    slope(shape)             # error: missing attribute `y` when it is `Flat`
```

Like an instance, a list, set or dict is held by reference, so a change made through a second name, or
by a function it is passed to, is seen by every holder. After an element is removed the collection
may be empty, so nothing is claimed about its elements. Calling a method the checker does not know
on a collection also resets it to `Unknown`. `keys()`, `values()` and `items()` of a dict give a
view of it (`dict_values[int]`), which shows what the dict holds when the view is gone through,
not when it was made.
