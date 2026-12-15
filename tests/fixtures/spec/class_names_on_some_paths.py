"""Names a class body binds on some paths only (data model 3.3.2, 4.2.1, 8.8).

A class has as attributes what its body bound. Where the body did not bind a name, reading it
finds what a base has, and raises `AttributeError` where none has it.
"""

import sys

unknown = getattr(sys, sys.argv[0], None)


class Log(object):
    ran = 0


class Runs(object):
    def __init__(self, number):
        self.number = number

    def __get__(self, instance, owner=None):
        Log.ran = self.number
        return self.number


class Fails(object):
    def __get__(self, instance, owner=None):
        Log.ran = 500
        raise AttributeError("never there")


class Base(object):
    plain = 1
    read = Runs(2)

    if unknown:
        maybe = 3

        def method(self):
            return 4


reveal_type(hasattr(Base, "plain"))  # expect: Literal[True]
reveal_type(hasattr(Base, "maybe"))  # expect: bool
reveal_type(hasattr(Base(), "maybe"))  # expect: bool
reveal_type(hasattr(Base, "method"))  # expect: bool
reveal_type(getattr(Base, "maybe", "default"))  # expect: Literal[3] | Literal["default"]
reveal_type(getattr(Base(), "maybe", "default"))  # expect: Literal[3] | Literal["default"]


# Bound again on some paths: one value or the other, and certainly there.
class Again(object):
    number = 5
    if unknown:
        number = 6


reveal_type(Again.number)  # expect: int
reveal_type(hasattr(Again, "number"))  # expect: Literal[True]


# Where the body does not bind it, the base's.
class Derived(Base):
    if unknown:
        plain = "own"
        read = "own"
        missing = Fails()


reveal_type(Derived.plain)  # expect: Literal["own"] | Literal[1]
reveal_type(hasattr(Derived, "plain"))  # expect: Literal[True]

# The base's descriptor answers on the paths where the subclass has nothing.
Log.ran = 0
reveal_type(Derived().read)  # expect: Literal["own"] | Literal[2]
reveal_type(Log.ran)  # expect: int

# Asking for one that raises is as not having it.
reveal_type(hasattr(Derived(), "missing"))  # expect: Literal[False]
reveal_type(getattr(Derived(), "missing", "default"))  # expect: Literal["default"]
