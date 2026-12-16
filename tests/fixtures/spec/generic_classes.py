# Generic classes (3.3.5, emulating generic types; 3.3.3.2, resolving MRO entries): a class that
# inherits from `Generic[T]` has what any other class has, and `C[int]` stands for `C` where a class
# lists it as a base, through its `__mro_entries__`, and where it is called.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import typing
from abc import ABCMeta
from typing import Generic, Protocol, TypeVar

T = TypeVar("T")
U = TypeVar("U")


class Box(Generic[T]):
    kind = "box"

    def __init__(self, held):
        self.held = held

    def get(self):
        return self.held


reveal_type(Box(1).get())  # expect: Literal[1]
reveal_type(Box.kind)  # expect: Literal["box"]
reveal_type(hasattr(Box(1), "missing"))  # expect: Literal[False]
reveal_type(Box.__name__)  # expect: Literal["Box"]


# Listed as a base with what it is of, or through a name that holds that.
class Ints(Box[int]):
    def twice(self):
        return self.get() * 2


reveal_type(Ints(2).get())  # expect: Literal[2]
reveal_type(Ints(2).twice())  # expect: Literal[4]
reveal_type(Ints.kind)  # expect: Literal["box"]
reveal_type(Ints.__bases__)  # expect: tuple[type[Box]]
reveal_type(issubclass(Ints, Box))  # expect: Literal[True]
reveal_type(isinstance(Ints(1), Box))  # expect: Literal[True]
reveal_type(hasattr(Ints(1), "missing"))  # expect: Literal[False]


class Quoted(Box["Ints"]):
    pass


reveal_type(Quoted(3).get())  # expect: Literal[3]


class Still(Box[T], Generic[T]):
    def get(self):
        return (super().get(), "still")


reveal_type(Still(1).get())  # expect: tuple[Literal[1], Literal["still"]]


class Deep(Still[str]):
    pass


reveal_type(Deep("a").get())  # expect: tuple[Literal["a"], Literal["still"]]


class Two(typing.Generic[T, U]):
    def both(self):
        return 2


class Pair(Two[int, str], Box[int]):
    pass


reveal_type(Pair(5).both())  # expect: Literal[2]
reveal_type(Pair(5).get())  # expect: Literal[5]


# Called: an object of the class (`typing`'s alias calls it).
reveal_type(Box[int](4).get())  # expect: Literal[4]
reveal_type(Ints(1).__class__)  # expect: type[Ints]


# With type parameters (8.10.2).
class New[X]:
    def __init__(self, held):
        self.held = held


class FromNew(New[int]):
    pass


class NewFrom[X](Box[X]):
    pass


reveal_type(FromNew(6).held)  # expect: Literal[6]
reveal_type(NewFrom(7).get())  # expect: Literal[7]


# Protocols, and classes made by `ABCMeta`.
class Sized(Protocol[T]):
    def size(self):
        return 8


class Known(Sized[int]):
    pass


class Base(Generic[T], metaclass=ABCMeta):
    def name(self):
        return "base"


class Derived(Base[int]):
    pass


reveal_type(Known().size())  # expect: Literal[8]
reveal_type(Derived().name())  # expect: Literal["base"]


# A class that says what subscripting it gives.
class Other:
    def get(self):
        return "other"


class Picks:
    def __class_getitem__(cls, item):
        return Other

    def get(self):
        return "picks"


class Picked(Picks[int]):
    pass


reveal_type(Picked().get())  # expect: Literal["other"]
reveal_type(Picks[int]().get())  # expect: Literal["other"]


class Meta(type):
    def __getitem__(cls, item):
        return Other


class ByMeta(metaclass=Meta):
    def get(self):
        return "by meta"


class Got(ByMeta[int]):
    pass


reveal_type(Got().get())  # expect: Literal["other"]


# Builtins, which are generic too.
class Names(dict[str, int]):
    def first(self):
        return 1


names = Names()
names["a"] = 2
reveal_type(names["a"])  # expect: Literal[2]
reveal_type(names.first())  # expect: Literal[1]


# What is wrong with a class like any other is wrong with a generic one.
try:
    Box()
    made = "made"
except TypeError:
    made = "raised"
reveal_type(made)  # expect: Literal["raised"]


class Empty(Generic[T]):
    pass


try:
    Empty(1)
    made = "made"
except TypeError:
    made = "raised"
reveal_type(made)  # expect: Literal["raised"]
try:
    Ints(1).missing
    made = "made"
except AttributeError:
    made = "raised"
reveal_type(made)  # expect: Literal["raised"]
