# An object copied without running `__init__`: made by `cls.__new__(cls)`, then given what
# another has set on it through `__dict__`. peewee's query methods copy the query this way
# before changing the copy (`@Node.copy`), so a query built by chaining them was unknown.


class Node(object):
    def __init__(self):
        self.flag = True

    def clone(self):
        obj = self.__class__.__new__(self.__class__)
        obj.__dict__ = self.__dict__.copy()
        return obj

    @staticmethod
    def copying(method):
        def inner(self, *args, **kwargs):
            clone = self.clone()
            method(clone, *args, **kwargs)
            return clone
        return inner


class Query(Node):
    def __init__(self, table):
        super(Query, self).__init__()
        self.table = table
        self.cond = None

    @Node.copying
    def where(self, cond):
        self.cond = cond

    def sql(self):
        return self.table + self.cond


reveal_type(Node.__new__(Node))
query = Query("t")
reveal_type(query.clone().table)
narrowed = query.where(1)
reveal_type(narrowed)
reveal_type(narrowed.cond)
reveal_type(query.cond)                   # the copy was changed, not the query
narrowed.sql()                            # error: unsupported operand types for `+`


# `dict(other.__dict__)` copies as well.
class Point(object):
    def __init__(self, x):
        self.x = x

    def copied(self):
        other = Point.__new__(Point)
        other.__dict__ = dict(self.__dict__)
        return other


reveal_type(Point(1).copied().x)


# A class with its own `__new__` makes what it likes, and one with `__slots__` has no
# `__dict__` to copy: neither is known.
class Interned(object):
    def __new__(cls):
        return "interned"


class Slotted(object):
    __slots__ = ("x",)

    def __init__(self):
        self.x = 1

    def clone(self):
        obj = self.__class__.__new__(self.__class__)
        obj.__dict__ = self.__dict__.copy()
        return obj


reveal_type(Interned.__new__(Interned))
reveal_type(Slotted().clone())


# `del mapping[key]` changes the dict, and is not a statement the checker gives up on: what
# the function returns is still known.
def without(options, name):
    del options[name]
    return options


reveal_type(without({"a": 1, "b": 2}, "a"))


# A call whose unpacked arguments are not known (`**overrides`, used for more than handing
# on) is a call of code that is not followed: what it is handed may change, but the rest of
# the function is followed. A value set on the object itself (`self.state`) is not handed
# the object when called, as a method of its class would be.
from unseen import make_state


class Context(object):
    def __init__(self):
        self.stack = []
        self.state = make_state()

    def __call__(self, **overrides):
        if overrides.get("scope") == 0:
            del overrides["scope"]
        self.stack.append(self.state)
        self.state = self.state(**overrides)
        return self


reveal_type(Context()(scope=1))
