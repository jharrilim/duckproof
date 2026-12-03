# Methods made by a factory are closures, each over the arguments its own call was given.
# When code that is not followed may run one, it may change the objects it reaches, and
# rebind what it declares `nonlocal`; what it only reads is as it was. Before, every variable
# of the factory's call was forgotten, so each method stood for all of them: peewee's
# `__lt__` and `__radd__` both built `Expression(rhs, op, self)` and `Expression(self, op, rhs)`.
from unseen import render


class Expression(object):
    def __init__(self, lhs, op, rhs):
        self.lhs = lhs
        self.op = op
        self.rhs = rhs


class Column(object):
    def _e(op, inv=False):
        def inner(self, rhs):
            if inv:
                return Expression(rhs, op, self)
            return Expression(self, op, rhs)
        return inner
    __lt__ = _e("<")
    __radd__ = _e("+", inv=True)

    def __init__(self, name):
        self.name = name


class Entity(Column):
    pass


# Code that is not followed is given an object whose methods it may call.
render(Entity("users"))

c = Column("id")
reveal_type((c < 1).lhs)
reveal_type(Column.__radd__(c, 1).lhs)
reveal_type(c)


# A closure that declares `nonlocal`, or holds a function that does, may rebind it.
def counter():
    count = 0

    def bump():
        def again():
            nonlocal count
            count = count + 1
        again()

    def read():
        return count
    return bump, read


bump, read = counter()
render(bump)
reveal_type(read())


# Objects made in a loop, put in a dict: still in it, as objects that stand for each of them.
def columns(names):
    made = {}
    for name in names:
        made[Column(name)] = name
    return made


reveal_type(columns(["a", "b"]))
