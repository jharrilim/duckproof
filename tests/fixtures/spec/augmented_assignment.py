# Augmented assignment, as the Python language reference defines it (7.2.1), with the in-place
# methods of the data model (3.3.8): `target op= value` evaluates the target once, and the
# value; calls the in-place method (`__iadd__`, `__ior__`, ...) if the type has one, or else
# the binary operator, as `target op value` would; and binds the result to the target. The
# mutable builtins change in place (a list with `+=` and `*=`, a set with `|=`, `&=`, `^=`
# and `-=`, a dict with `|=`), so every name for the object sees it; ints, strs and tuples
# have no in-place methods, and the target is bound to a new value.
#
# Each `# expect:` is what Python determines at that point, written as the checker writes
# types: the conformance test (tests/spec.rs) compares the checker's answer with it, and has
# Python confirm it.

# --- Ints and bools: a new value, bound to the name.
flags = 1
flags |= 4
reveal_type(flags)  # expect: Literal[5]
mask = 6
mask &= 3
reveal_type(mask)  # expect: Literal[2]
bits = 5
bits ^= 1
reveal_type(bits)  # expect: Literal[4]
shifted = 3
shifted <<= 2
reveal_type(shifted)  # expect: Literal[12]
count = 10
count -= 4
reveal_type(count)  # expect: Literal[6]
ready = False
ready |= True
reveal_type(ready)  # expect: Literal[True]

# --- A set changes in place: another name for it sees the change.
seen = {1}
same = seen
seen |= {2}
reveal_type(seen is same)  # expect: Literal[True]
reveal_type(same)  # expect: set[int]
kept = {1, 2, 3}
also = kept
kept &= {2, 3}
kept -= {3}
kept ^= {4}
reveal_type(kept is also)  # expect: Literal[True]
reveal_type(also)  # expect: set[int]

# --- A dict too, with `|=`.
settings = {"debug": False}
shared = settings
settings |= {"port": 8000}
reveal_type(shared is settings)  # expect: Literal[True]
reveal_type(shared["port"])  # expect: Literal[8000]
reveal_type(len(shared))  # expect: Literal[2]

# --- A list with `+=` and `*=`.
items = [1]
alias = items
items += [2]
reveal_type(len(alias))  # expect: Literal[2]
items *= 2
reveal_type(len(alias))  # expect: Literal[4]
reveal_type(items is alias)  # expect: Literal[True]

# --- A tuple or a str has none: the name is bound to a new one, and the other keeps the old.
pair = (1,)
first = pair
pair += (2,)
reveal_type(first)  # expect: tuple[Literal[1]]
reveal_type(pair)  # expect: tuple[Literal[1], Literal[2]]
text = "a"
before = text
text += "b"
reveal_type(before)  # expect: Literal["a"]
reveal_type(text)  # expect: Literal["ab"]

# --- An item as the target: read, combined, and set again.
counts = {"a": 1}
counts["a"] += 1
reveal_type(counts["a"])  # expect: Literal[2]
nums = [3, 4]
nums[0] *= 3
reveal_type(nums[0])  # expect: Literal[9]


# --- An attribute as the target.
class Box:
    def __init__(self):
        self.items = set()
        self.count = 0


box = Box()
box.items |= {"k"}
reveal_type(box.items)  # expect: set[str]
box.count += 1
reveal_type(box.count)  # expect: Literal[1]

# --- The target is evaluated once: what it calls, it calls once.
calls = []


def pick():
    calls.append(1)
    return box


pick().count += 1
reveal_type(len(calls))  # expect: Literal[1]
reveal_type(box.count)  # expect: Literal[2]
keys = []


def key():
    keys.append(1)
    return "a"


counts[key()] += 1
reveal_type(len(keys))  # expect: Literal[1]
reveal_type(counts["a"])  # expect: Literal[3]


# --- A class of the program's own with an in-place method: it is called, and what it gives is
# bound to the target.
class Tags:
    def __init__(self):
        self.names = []

    def __ior__(self, other):
        self.names.append(other)
        return self


tags = Tags()
other_name = tags
tags |= "red"
reveal_type(tags is other_name)  # expect: Literal[True]
reveal_type(other_name.names)  # expect: list[str]
reveal_type(len(other_name.names))  # expect: Literal[1]


# Without one, the binary operator: a new object.
class Point:
    def __init__(self, x):
        self.x = x

    def __add__(self, other):
        return Point(self.x + other)


point = Point(1)
origin = point
point += 2
reveal_type(point is origin)  # expect: Literal[False]
reveal_type(point.x)  # expect: Literal[3]
reveal_type(origin.x)  # expect: Literal[1]


# One that gives `NotImplemented` hands it on to the binary operator.
class Lazy:
    def __init__(self, n):
        self.n = n

    def __iadd__(self, other):
        return NotImplemented

    def __add__(self, other):
        return Lazy(self.n + other)


lazy = Lazy(1)
lazy += 5
reveal_type(lazy.n)  # expect: Literal[6]


# --- A function that collects with `|=` gives what it collected.
def union_of(names):
    found = set()
    found |= set(names)
    return found


reveal_type(union_of(["a", "b"]))  # expect: set[str]
