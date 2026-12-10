# Identity comparisons, as the Python language reference defines them (6.10.3): `x is y` is
# true exactly when `x` and `y` are the same object. Each `object()` is a new object, as a
# sentinel is made; two objects made apart are two objects; an object is never a value of
# another kind. Whether equal strings or numbers are one object is not said by the language.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from unseen import unknown_flag

empty = object()
other = object()
reveal_type(empty is empty)  # expect: Literal[True]
reveal_type(empty is other)  # expect: Literal[False]
reveal_type(empty is not other)  # expect: Literal[True]
reveal_type(empty is None)  # expect: Literal[False]


class Box(object):
    pass


a = Box()
b = Box()
c = a
reveal_type(a is c)  # expect: Literal[True]
reveal_type(a is b)  # expect: Literal[False]
reveal_type(a is not b)  # expect: Literal[True]
reveal_type(a is None)  # expect: Literal[False]
reveal_type(a is empty)  # expect: Literal[False]
reveal_type(a is "a")  # expect: Literal[False]

items = [1]
same = items
copy = [1]
reveal_type(items is same)  # expect: Literal[True]
reveal_type(items is copy)  # expect: Literal[False]
reveal_type({} is {})  # expect: Literal[False]

# --- A value that is one of two objects: which, is not known here.
either = a if unknown_flag else b
reveal_type(either is a)  # expect: bool
reveal_type(either is empty)  # expect: Literal[False]


# --- A class or function a module makes once, by its statement: one object each.
def f():
    pass


def g():
    pass


reveal_type(Box is Box)  # expect: Literal[True]
reveal_type(f is f)  # expect: Literal[True]
reveal_type(f is g)  # expect: Literal[False]
reveal_type(Box is f)  # expect: Literal[False]


# --- Narrowed by identity: what a name holds is that object where `is` holds, and not it
# where `is not` does.
def unwrap(value):
    if value is empty:
        return "nothing"
    return value


reveal_type(unwrap(empty))  # expect: Literal["nothing"]
reveal_type(unwrap("held"))  # expect: Literal["held"]
held = empty if unknown_flag else "text"
if held is not empty:
    reveal_type(held)  # expect: Literal["text"]


# --- A lazy object, as django's settings are: a class attribute default, a sentinel put in
# the object's `__dict__`, and a property asking whether it is still there.
class Lazy(object):
    _wrapped = None

    def __init__(self):
        self.__dict__["_wrapped"] = empty

    @property
    def configured(self):
        return self._wrapped is not empty

    def configure(self, value):
        self.__dict__["_wrapped"] = value


lazy = Lazy()
reveal_type(lazy.configured)  # expect: Literal[False]
lazy.configure("settings")
reveal_type(lazy.configured)  # expect: Literal[True]
