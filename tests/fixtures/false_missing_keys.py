# Keys a dict holds that the checker once said it did not, each an error Python does not raise.
import atexit
import os
import sys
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


# `dict(x, b=...)` evaluates every argument before it copies `x`: a keyword may change it.
source = {"a": 1}
merged = dict(source, b=source.pop("a"))
reveal_type(len(merged))
reveal_type("a" in merged)
other = {"a": 1}
grown = dict(other, b=other.update(c=2))
reveal_type(grown["c"])


# What `update` is given by keyword is put in under each name.
settings = {"a": 1}
settings.update({"b": 2}, c=3)
reveal_type(settings["c"])


# The running module, read out of `sys.modules`, is the module itself: what is put into it
# through there is in its names.
cache = {}
sys.modules[__name__].cache["x"] = 1
reveal_type(cache["x"])
level = 0
sys.modules[__name__].level = "high"
reveal_type(level)


# A function handed to code that may call it later may call the functions around it, and
# change what the functions around those hold.
def register(hook):
    atexit.register(hook)


def through_helper():
    state = {}

    def bump():
        state["n"] = 1

    def hook():
        bump()

    register(hook)
    atexit._run_exitfuncs()
    return state["n"]


def two_frames_up():
    state = {}

    def middle():
        def hook():
            state["n"] = 1

        register(hook)

    middle()
    atexit._run_exitfuncs()
    return state["n"]


reveal_type(through_helper())
reveal_type(two_frames_up())
