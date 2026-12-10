# Function objects, as the data model defines them (3.2, "User-defined functions"): each run of
# a `def` makes a new function with an empty `__dict__` of its own, which holds whatever
# attributes are set on it; `__name__`, `__doc__` and `__qualname__` are not kept there. A
# bound method reads the attributes of its function, and cannot be given any. `functools.wraps`
# and `functools.update_wrapper` copy the wrapped function's `__dict__` and keep it as
# `__wrapped__`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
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
