# A test of what an object gets from its class, in a function: the value the class holds now is
# forgotten there, since the body runs later, but the branch that value rules out runs only if
# something changes the class first. What fails only on that branch is not a call that may
# fail. Django's `Query.join` tells a `BaseTable` (`join_type = None` on the class) from a
# `Join` this way before reading `join.nullable`.
import sys


class BaseTable(object):
    join_type = None

    def __init__(self, name):
        self.table_name = name


class Join(object):
    def __init__(self, name, join_type, nullable):
        self.table_name = name
        self.join_type = join_type
        self.nullable = nullable


def join(table):
    if table.join_type:
        if table.nullable:
            return "LEFT OUTER JOIN"
        return "INNER JOIN"
    return None


def tables(name):
    join(BaseTable(name))
    join(Join(name, "INNER JOIN", True))


# The other way round: a class that says it is joined, so the `else` branch is the one that
# only a change to the class opens.
class Joined(object):
    joined = True

    def __init__(self, name):
        self.table_name = name


def alias(table):
    if table.joined:
        return table.table_name
    else:
        return table.alias


def aliases(name):
    alias(Joined(name))


# An object that has the attribute itself: its value is the object's, which is not forgotten
# for this reason, and the path is one the object can take.
class Plain(object):
    join_type = None

    def __init__(self, join_type):
        self.join_type = join_type


def plains():
    join(Plain(len(sys.argv) > 1))  # warning: `Plain` has no attribute `nullable`


# Not a test of the class's value: the object is not known to be one with the attribute.
def unknown(table):
    join(table)
