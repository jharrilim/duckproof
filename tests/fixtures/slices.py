# A slice of a list, tuple, string, `bytes` or `range` is a new one of the same kind holding what
# is between the bounds, worked out as Python does (negative bounds count from the end, bounds
# past the end are moved to it, a negative step goes backwards). Where the items and bounds are
# known, so is what it holds. An object of the project is asked with its `__getitem__`, handed a
# `slice`. A step of zero raises. Before, every slice was `Unknown`, and what was sliced was
# handed to code not followed.
import os

names = ["ann", "bob", "cy"]
reveal_type(names[1:])
reveal_type(names[::-1])
reveal_type("duckproof"[4:])
reveal_type("abcdef"[-2:])
reveal_type((1, "x", 2.0)[:2])
reveal_type(range(10)[2:8:3])
reveal_type(b"abc"[1:])

start = int(os.environ.get("START", "1"))
reveal_type(names[start:])
reveal_type((1, "x")[start:])


class Query(object):
    def __init__(self):
        self.limit = None

    def __getitem__(self, value):
        if isinstance(value, slice):
            self.limit = "set"
            return self
        return "one item"


query = Query()
reveal_type(query[0:10])
reveal_type(query.limit)

# The slice is a new list, holding the same objects.
boxes = [query]
boxes[:][0].limit = "again"
reveal_type(query.limit)


def every_none(items):
    return items[::0]  # error: slice step cannot be zero (when items is a list)


every_none([1, 2])
