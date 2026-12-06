# `any` and `all` go through the generator they are handed at once, as Python does, until an
# item decides: `any` at the first truthy one, `all` at the first falsy one. What the items
# before that do is followed, a missing attribute included; what comes after is not asked. Before,
# such a generator was taken to run later, if at all, so nothing in it was reported (peewee's
# `any(cte._recursive for cte in self._cte_list)`).
import os
import unittest


class Item(object):
    def __init__(self, flag):
        self.flag = flag


class Plain(object):
    pass


class Query(object):
    def __init__(self):
        self.items = [Item(True)]

    def recursive(self):
        return any(item.flagx for item in self.items)  # error: no attribute flagx


class TestQuery(unittest.TestCase):
    def test_recursive(self):
        Query().recursive()


# The first decides: the second, which has no `flag`, is never asked.
decided = [Item(True), Plain()]
reveal_type(any(item.flag for item in decided))
undecided = [Item(False), Item(True)]
reveal_type(any(item.flag for item in undecided))
reveal_type(all(item.flag for item in undecided))

# One that may decide: what follows starts from wherever it stopped.
seen = []
any(seen.append(1) or item.flag for item in [Item(bool(os.environ.get("FLAG"))), Item(True)])
reveal_type(len(seen))


# What is required of what the generator goes through is still required: `None` cannot be
# gone through, whether or not `all` stops early.
def has(items, wanted):
    return any(item == wanted for item in items)


def contains(items, wanted_all):
    return all(has(None, wanted) for wanted in wanted_all)  # error: None is not iterable


contains([1], [1])
