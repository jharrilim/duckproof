# Reading an attribute that the class answers with its own code: `__getattr__` when nothing
# else has the name, or `__get__` of a descriptor the class holds. When the class and the hook
# are the project's, the hook is followed and gives what it returns. Before, it ran unseen,
# and the object (and all it held) was forgotten. peewee makes every column this way:
# `table.c.name` is a `ColumnFactory` from a descriptor, whose `__getattr__` makes a `Column`.


class Column(object):
    def __init__(self, source, name):
        self.source = source
        self.name = name

    def __hash__(self):
        return hash((self.source, self.name))

    def __eq__(self, other):
        return Expression(self, "=", other)


class Expression(object):
    def __init__(self, lhs, op, rhs):
        self.lhs = lhs
        self.op = op
        self.rhs = rhs


class Factory(object):
    __slots__ = ("node",)

    def __init__(self, node):
        self.node = node

    def __getattr__(self, attr):
        return Column(self.node, attr)


class Dynamic(object):
    __slots__ = ()

    def __get__(self, instance, owner=None):
        if instance is not None:
            return Factory(instance)
        return self


class Table(object):
    c = Dynamic()

    def __init__(self, name):
        self.name = name


users = Table("users")
reveal_type(users.c)
reveal_type(users.c.id)
reveal_type(users.c.id.name)
users.c.id.nmae                           # error: `Column` has no attribute `nmae`


# `getattr` with a name that is one of a few known strings reads each.
def column(source, **names):
    for key in names:
        return getattr(source, key)


reveal_type(column(users.c, username=1))


# A comparison method of the project's gives what it returns: an expression here.
reveal_type(users.c.id == 1)

# Hashing runs `__hash__`, which changes nothing here: the column, and the table it holds,
# stay known.
keys = {users.c.id: 1}
reveal_type(keys)
reveal_type(users)


# A comparison involving something not known may run a method that gives anything.
from unseen import thing

reveal_type(thing == 1)
