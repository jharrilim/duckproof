# Keys a dict holds that the checker once said it did not, each an error Python does not raise.
import os
from collections import defaultdict
from copy import copy
from dataclasses import dataclass


# A dataclass's objects are equal when their fields are: `@dataclass` writes an `__eq__` that is
# not in the class body. Another object equal to a key finds its entry.
@dataclass(frozen=True)
class Point:
    x: int


seen = {Point(1): "one"}
reveal_type(seen[Point(1)])


# Python puts `__module__` and `__doc__` in a class's `__dict__`, and `__module__` and
# `__qualname__` in the namespace a metaclass is handed.
class Plain:
    size = 2


reveal_type(Plain.__dict__["__module__"])
reveal_type(Plain.__dict__["size"])


class Named(type):
    def __new__(mcs, name, bases, namespace):
        namespace["where"] = namespace["__module__"] + "." + namespace["__qualname__"]
        return super().__new__(mcs, name, bases, namespace)


class Tagged(metaclass=Named):
    pass


reveal_type(Tagged.where)


# A class attribute set on one path only is, on the others, what the class inherits, as that
# is when it is read: here, what the base was given after.
class Base:
    pass


class Derived(Base):
    pass


def hello():
    return "hello"


if os.environ.get("DUCKPROOF_FIXTURE_UNSET"):
    Derived.handler = None
Base.handler = staticmethod(hello)
reveal_type(Derived.handler)


# A generator expression runs as it is gone through, when the dict may hold the key.
counts = {}
later = (counts[name] for name in ["a"])
counts["a"] = 1
reveal_type(list(later))


# A copy of a `defaultdict` is one too, with the same factory.
groups = defaultdict(list)
reveal_type(groups.copy()["x"])
reveal_type(copy(groups)["x"])


# An item put into one of several objects is put by the `__setitem__` of whichever it is.
log = {}


class First:
    def __setitem__(self, key, value):
        log[key] = value


class Second:
    def __setitem__(self, key, value):
        log[key] = value


target = First() if os.environ.get("DUCKPROOF_FIXTURE_UNSET") else Second()
target["x"] = 1
reveal_type(log["x"])
reveal_type(len(log))
