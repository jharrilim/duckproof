---
title: Collections
description: How tuples, lists, sets and dicts are tracked.
---

A tuple is tracked element by element (`tuple[Literal[1], Literal["a"]]`), so indexing, unpacking
and `len` are exact and an out-of-range index is an error. So are lists, dicts and sets where the
program fixes what is in them: a list's items in order, a dict's keys one by one, each with its value,
and a set's members (up to 64 of each):

```python
names = []
names.append("ann")
names.append("bob")
reveal_type(names[1])        # Literal["bob"]
reveal_type(len(names))      # Literal[2]
names[2]                     # error: index 2 is out of range

sizes = {"small": 1}
sizes["large"] = 3
sizes["huge"]                # error: `Literal["huge"]` is not a key

shapes = [Point(1, 2), Flat(1)]
for shape in shapes:
    slope(shape)             # error: `Flat` cannot be passed as `coords`: missing attribute `y`
```

Past that (a loop that goes round an unknown number of times, a key or item not known), a collection is
known by the join of everything put into it, and its length is not. Which keys and members can be told
apart is under [Values and collections](../../coverage/language/#values-and-collections).

Like an instance, a list, set or dict is held by reference, so a change made through a second name, or
by a function it is passed to, is seen by every holder. After an
element is removed from one known only by what was put in, it may be empty, so what its elements lack is a
warning. Calling a method of a collection that is not modelled resets what it holds to `Unknown`. `keys()`, `values()` and `items()` of a dict give a
view of it (`dict_values[int]`), which shows what the dict holds when the view is gone through,
not when it was made.
