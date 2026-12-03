# Objects handed to the builtins that go through, sort, format or look up values. Before,
# each of these forgot the object: peewee's columns, sorted to render an UPDATE, became
# unknown, and with them the query.
import sys
import types


class Column(object):
    def __init__(self, name):
        self.name = name

    def __lt__(self, other):
        return Expression(self, "<", other)

    def get_sort_key(self):
        return (self.name,)

    # Not iterable, though `__getitem__` would otherwise make it so.
    def __getitem__(self, item):
        return Expression(self, "[]", item)
    __iter__ = None


class Expression(object):
    def __init__(self, lhs, op, rhs):
        self.lhs = lhs
        self.op = op
        if isinstance(rhs, types.GeneratorType):     # never, for an object of the project's
            rhs = tuple(rhs)
        self.rhs = rhs


class Row(object):
    def __init__(self, *values):
        self.values = values

    def __iter__(self):
        return iter(self.values)


class Context(object):
    def sort_key(self, item):
        return item[0].get_sort_key()


# `list`, `tuple` and `sorted` go through an object with its own `__iter__`.
c = Column("id")
reveal_type(list(Row(c, 1)))
reveal_type(sorted([(c, 1)]))
reveal_type(sorted([(c, 1)], key=Context().sort_key))
reveal_type(c < c)
reveal_type(c)


# `isinstance` with a class of `types` (functions, generators, modules): never true of an
# object whose class is built only from the project's.
reveal_type(isinstance(c, types.GeneratorType))


# Something that cannot be gone through raises, and nothing after it runs.
def first(value):
    items = tuple(value)
    return items[0]


first(c)                                  # error: `Column` is not iterable


def loop(value):
    for item in value:
        pass
    return value.nmae


loop(c)                                   # error: `Column` is not iterable


# A dict looks a key up by hashing it: the key is still known after.
names = {c: "id"}
reveal_type(names[c])
reveal_type(names)


# A string formatted with `%` is a string, and what it is formatted with is still known.
reveal_type("%s = %d" % (c.name, 1))
reveal_type("t%d" % len(sys.argv))
reveal_type(c)
reveal_type(7 % -3)
1 % "a"                                   # error: unsupported operand types for `%`


# A call that never returns ends the path, when its value is assigned as when it is not.
def fail(value):
    raise ValueError(value)


def maybe(value, flag):
    if flag:
        value = fail(value)
    return value


reveal_type(maybe(c, len(sys.argv)))
