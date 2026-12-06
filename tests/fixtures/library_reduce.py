# What `functools.reduce` does, as the library module declares it: the function called with what
# it gave so far and each item in turn; with one item and nothing to start from, that item, the
# function not called. So what it is handed is not handed to code that is not followed.
import functools
import operator
from functools import reduce


class Table(object):
    def __init__(self, name):
        self.name = name


class Column(object):
    def __init__(self, table, name):
        self.table = table
        self.name = name

    def __and__(self, other):
        return Both(self, other)


class Both(object):
    def __init__(self, lhs, rhs):
        self.lhs = lhs
        self.rhs = rhs


users = Table("users")
one = Column(users, "id")
# One item: it is what is given back, and nothing else is done to it.
only = reduce(operator.and_, (one,))
reveal_type(only)
reveal_type(only.table.name)


# Each item in turn, through a function of the project's.
def both(lhs, rhs):
    return Both(lhs, rhs)


two = Column(users, "name")
joined = functools.reduce(both, (one, two))
reveal_type(joined)
reveal_type(joined.rhs.name)

# With something to start from.
started = reduce(both, (two,), one)
reveal_type(started.lhs.name)

# A function not followed is handed the items, as before.
handed = reduce(operator.and_, (one, two))
reveal_type(handed)
