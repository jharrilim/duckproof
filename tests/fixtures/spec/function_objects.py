# Function objects, as the data model defines them (3.2, "User-defined functions"): each run of
# a `def` makes a new function with an empty `__dict__` of its own, which holds whatever
# attributes are set on it; `__name__`, `__doc__` and `__qualname__` are not kept there. A
# bound method reads the attributes of its function, and cannot be given any. `functools.wraps`
# and `functools.update_wrapper` copy the wrapped function's `__dict__` and keep it as
# `__wrapped__`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import abc
import functools
import weakref

from unseen import unknown_flag

registry = {"ready": False}


class Box(object):
    pass


def mark_ready():
    registry["ready"] = True


# --- What is set on a function is there to read back, and to use.
def holder():
    return 0


holder.tag = "first"
reveal_type(holder.tag)  # expect: Literal["first"]
holder.tag = "second"
reveal_type(holder.tag)  # expect: Literal["second"]

holder.action = mark_ready
holder.action()
reveal_type(registry["ready"])  # expect: Literal[True]

box = Box()
holder.box = box
holder.box.size = 3
reveal_type(box.size)  # expect: Literal[3]


# --- Through `setattr`, `getattr`, `hasattr`, `vars` and `__dict__`.
def other():
    return 1


reveal_type(hasattr(other, "colour"))  # expect: Literal[False]
setattr(other, "colour", "red")
reveal_type(getattr(other, "colour"))  # expect: Literal["red"]
reveal_type(hasattr(other, "colour"))  # expect: Literal[True]
reveal_type(other.__dict__["colour"])  # expect: Literal["red"]
reveal_type(vars(other)["colour"])  # expect: Literal["red"]
other.__dict__["size"] = 2
reveal_type(other.size)  # expect: Literal[2]
del other.size
reveal_type(hasattr(other, "size"))  # expect: Literal[False]
reveal_type(getattr(other, "size", None))  # expect: None


# --- Set on one path only: there or not.
def sometimes():
    return 2


if unknown_flag:
    sometimes.note = "set"
reveal_type(getattr(sometimes, "note", None))  # expect: Literal["set"] | None


# --- `__name__` and `__doc__` are not in `__dict__`.
def named():
    """Doc."""


named.__name__ = "renamed"
reveal_type(named.__name__)  # expect: Literal["renamed"]
reveal_type("__name__" in named.__dict__)  # expect: Literal[False]
reveal_type(named.__dict__)  # expect: dict[Never, Never]


# --- Each run of a `def` makes a function of its own.
def make():
    def inner():
        return 3

    return inner


first = make()
second = make()
first.seen = True
reveal_type(hasattr(second, "seen"))  # expect: Literal[False]
reveal_type(first.seen)  # expect: Literal[True]


# --- A bound method reads its function's attributes.
class Thing(object):
    def method(self):
        return 4


Thing.method.flag = "on"
reveal_type(Thing().method.flag)  # expect: Literal["on"]


# --- `wraps` and `update_wrapper` copy `__dict__`, and keep the wrapped function.
def wrapped():
    return 5


wrapped.kind = "plain"


@functools.wraps(wrapped)
def wrapper():
    return wrapped()


reveal_type(wrapper.kind)  # expect: Literal["plain"]
reveal_type(wrapper.__wrapped__ is wrapped)  # expect: Literal[True]
reveal_type(wrapper.__wrapped__())  # expect: Literal[5]


def wrapper_too():
    return wrapped()


functools.update_wrapper(wrapper_too, wrapped)
reveal_type(wrapper_too.kind)  # expect: Literal["plain"]
reveal_type(wrapper_too.__wrapped__ is wrapped)  # expect: Literal[True]


# --- Handed to code not followed, a function may be given anything there; `weakref.ref` gives
# it nothing.
def handed():
    return 6


handed.count = 1
reference = weakref.ref(handed)
reveal_type(handed.count)  # expect: Literal[1]


# --- Special names (3.2, 3.3.2): a function has those its type defines, a bound method its own
# besides, and either has what is set on the function, by a library's decorator too. No other: it cannot be
# gone through, subscripted or measured.
def one_decorator(function):
    return function


reveal_type(hasattr(one_decorator, "__iter__"))  # expect: Literal[False]
reveal_type(hasattr(one_decorator, "__len__"))  # expect: Literal[False]
reveal_type(hasattr(lambda: 1, "__iter__"))  # expect: Literal[False]
reveal_type(hasattr(Thing().method, "__iter__"))  # expect: Literal[False]
reveal_type(hasattr(one_decorator, "__name__"))  # expect: Literal[True]
reveal_type(hasattr(one_decorator, "__call__"))  # expect: Literal[True]
reveal_type(hasattr(one_decorator, "__self__"))  # expect: Literal[False]
reveal_type(hasattr(Thing().method, "__self__"))  # expect: Literal[True]
reveal_type(hasattr(one_decorator, "__wrapped__"))  # expect: Literal[False]
reveal_type(hasattr(wrapper, "__wrapped__"))  # expect: Literal[True]


@abc.abstractmethod
def marked_abstract(self):
    return 1


reveal_type(hasattr(marked_abstract, "__isabstractmethod__"))  # expect: Literal[True]


def given_one():
    return 1


given_one.__iter__ = None
reveal_type(hasattr(given_one, "__iter__"))  # expect: Literal[True]


# So a function that takes one decorator or a list of them goes the one way with each.
def apply(decorators, function):
    if hasattr(decorators, "__iter__"):
        for decorator in decorators[::-1]:
            function = decorator(function)
        return function
    return decorators(function)


reveal_type(apply(one_decorator, other) is other)  # expect: Literal[True]
reveal_type(apply([one_decorator, one_decorator], other) is other)  # expect: Literal[True]


# --- Handed to code not followed, it may have been given any attribute there, but for the special
# methods that are looked up on the type alone (3.3.12): set on a function, they do nothing.
reveal_type(hasattr(handed, "__len__"))  # expect: Literal[False]


def measured():
    return 1


named_in_a_string = "__exit__"
setattr(measured, named_in_a_string, 1)
reveal_type(hasattr(measured, "__exit__"))  # expect: Literal[True]
