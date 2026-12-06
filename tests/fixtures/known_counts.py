# How many items a value holds, when the source fixes that: a list whose items are known, a
# dict whose keys are all certainly there (and a view of one), what `sorted` makes of those,
# and a `range` whose bounds are known. A loop over any of them goes through it item by item,
# as Python does, rather than in passes that each follow the body again.
import os

names = ["a", "b"]
reveal_type(len(names))
counts = {"a": 1, "b": 2}
reveal_type(len(counts))
reveal_type(len(counts.items()))

# A key that may not be there: the count is not known, nor whether it holds anything.
maybe = {}
if os.environ.get("MAYBE"):
    maybe["x"] = 1
reveal_type(len(maybe))
reveal_type(bool(maybe))


# A dict that holds a key is truthy: `**kwargs` given a keyword, here.
def given(**kwargs):
    if kwargs:
        return "some"
    return None


reveal_type(given(a=1))
reveal_type(given())

# `sorted` gives as many as it is handed, in an order not worked out.
ordered = sorted(counts.items(), key=lambda item: item[1])
reveal_type(len(ordered))
first, second = ordered
reveal_type(first)
reveal_type(len(sorted(names)))

# The numbers of a `range` whose bounds are known, one by one.
reveal_type(range(3))
for i in range(1, 7, 3):
    reveal_type(i)
steps = []
for i in range(5, 0, -2):
    steps.append(i)
reveal_type(len(steps))
start, stop = range(2)
reveal_type(stop)
reveal_type(len(range(10, 4)))

# One that gives nothing: the body never runs.
untouched = "untouched"
for i in range(0):
    untouched = i
reveal_type(untouched)

# Too many to follow one by one, or not known which: numbers.
reveal_type(range(100))
picked = range(2) if os.environ.get("PICK") else range(3)
reveal_type(picked)

# Glued as peewee's `NodeList` glues: each node but the last, by its index.
nodes = ("x", "y", "z")
glued = []
for i in range(len(nodes) - 1):
    glued.append(nodes[i])
reveal_type(len(glued))
reveal_type(glued[1])
reveal_type(nodes[len(nodes) - 1])
