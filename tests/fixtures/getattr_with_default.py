# `getattr(object, "name", default)`: what `object.name` reads if the object has it, the default
# if it certainly does not, and either when that is not known. Before, the object was handed to
# code not followed, and forgotten with all it held: peewee's `WrappedNode` asks a column so for
# `_coerce`, and lost the column's table on every `desc()`.
import sys


class Table(object):
    def __init__(self, name):
        self.name = name


class Column(object):
    _coerce = True

    def __init__(self, table, name):
        self.table = table
        self.name = name


class Wrapped(object):
    def __init__(self, node):
        self.node = node
        self.coerce = getattr(node, "_coerce", True)
        self.converter = getattr(node, "_converter", None)


users = Table("users")
wrapped = Wrapped(Column(users, "id"))
reveal_type(wrapped.coerce)
reveal_type(wrapped.converter)
reveal_type(wrapped.node.table)
reveal_type(users)


# A class that answers any name, through `__getattr__`: it is asked.
class Anything(object):
    def __getattr__(self, name):
        return 1


reveal_type(getattr(Anything(), "missing", "default"))


# A property is read by running its getter, which may raise `AttributeError`: then the default.
class Lazy(object):
    @property
    def value(self):
        if len(sys.argv) > 5:
            raise AttributeError("value")
        return 2


reveal_type(getattr(Lazy(), "value", None))
getattr(Column(users, "id"), "name", None).upper()
getattr(Column(users, "id"), "table", None).missing  # error: `Table` has no attribute `missing`
