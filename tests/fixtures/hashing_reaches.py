# What hashing runs: `hash(value)` calls the value's `__hash__`, or for a tuple each item's in
# turn (through tuples inside it), and nothing else: not `__eq__`, and not the methods of what
# those objects hold, which their own `__hash__` reaches if it hashes them. Before, every
# object the value reached had its `__hash__` and `__eq__` run, which in peewee's rendering
# (`Column.__hash__` hashes its table, which holds its columns) followed thousands of calls.


class Counted(object):
    def __init__(self):
        self.hashed = 0
        self.compared = False

    def __hash__(self):
        self.hashed += 1
        return 1

    def __eq__(self, other):
        self.compared = True
        return self is other


class Holder(object):
    def __init__(self, inner):
        self.inner = inner

    def __hash__(self):
        return 7


inner = Counted()
holder = Holder(inner)
hash((holder, "key"))
reveal_type(inner.hashed)
reveal_type(inner.compared)

counted = Counted()
hash((counted, ("nested", counted)))
reveal_type(counted.compared)
reveal_type(counted.hashed)


# `in` compares what is looked for with each item, by `__eq__` only; a dict or set hashes it
# first. Not `<` or `!=`, and not the methods of what the items hold.
class Ordered(object):
    def __init__(self):
        self.ordered = False

    def __lt__(self, other):
        self.ordered = True
        return False

    def __eq__(self, other):
        return self is other

    def __hash__(self):
        return 3


first = Ordered()
second = Ordered()
reveal_type(first in [second])
reveal_type(first.ordered)
reveal_type(second.ordered)
keys = {Holder(Counted()): 1}
reveal_type(first in keys)
reveal_type(first.ordered)
