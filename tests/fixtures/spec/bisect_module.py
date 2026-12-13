# `bisect`, as the Python Library Reference defines it: `bisect_left(a, x, lo, hi)` and
# `bisect_right` (`bisect`) give the index where `x` would go in the sorted sequence `a`,
# found by comparing `x` with items of `a` by `<` alone; `insort_left` and `insort_right`
# (`insort`) then call `a.insert(index, x)`. Comparing runs the `__lt__` of an item or of `x`
# (or the reflected `__gt__`). Nothing else is done with them: neither is kept.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import bisect
from bisect import bisect_left, insort


class Field(object):
    def __init__(self, order, name):
        self.order = order
        self.name = name

    def __lt__(self, other):
        return self.order < other.order


# --- Where an item goes: an index. The list and the item are only compared.
first = Field(1, "first")
second = Field(2, "second")
fields = [first]
at = bisect.bisect(fields, second)
reveal_type(at)  # expect: Literal[1]
reveal_type(first.name)  # expect: Literal["first"]
reveal_type(second.name)  # expect: Literal["second"]
fields.insert(at, second)
reveal_type(fields[0].name)  # expect: Literal["first"]
reveal_type(bisect_left([1, 2, 3], 2))  # expect: Literal[1]
reveal_type(bisect.bisect_right((1, 2, 3), 2, 0, 3))  # expect: Literal[2]
reveal_type(bisect.bisect_left(fields, Field(0, "zero"), 0))  # expect: Literal[0]

# --- `insort` puts the item in the list.
third = Field(3, "third")
insort(fields, third)
reveal_type(third.name)  # expect: Literal["third"]
reveal_type(len(fields))  # expect: Literal[3]
reveal_type(fields[2].name)  # expect: Literal["third"]
numbers = [1, 3]
bisect.insort_left(numbers, 2)
reveal_type(numbers)  # expect: list[int]


# --- An object that keeps its items sorted, as django's model options keep their fields.
class Options(object):
    def __init__(self):
        self.local_fields = []

    def add_field(self, field):
        self.local_fields.insert(bisect.bisect(self.local_fields, field), field)


options = Options()
title = Field(2, "title")
body = Field(1, "body")
options.add_field(title)
options.add_field(body)
reveal_type(title.name)  # expect: Literal["title"]
reveal_type(body.name)  # expect: Literal["body"]
reveal_type(options.local_fields[0].name)  # expect: Literal["body"]


# --- Comparing runs the items' `__lt__`.
class Counted(object):
    compared = 0

    def __init__(self, order):
        self.order = order

    def __lt__(self, other):
        Counted.compared += 1
        return self.order < other.order


bisect.bisect([Counted(1), Counted(3)], Counted(2))
reveal_type(Counted.compared > 0)  # expect: Literal[True]
reveal_type(Counted.compared)  # expect: Literal[2]
