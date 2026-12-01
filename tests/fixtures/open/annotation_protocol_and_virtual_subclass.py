# A `type::annotation` warning for a value that does fit. An instance of a project class is said
# not to fit a declared class it does not inherit from, even when the declared class is a
# `Protocol` (which a value fits by structure) or an ABC that accepts it as a virtual subclass.
import abc
from typing import Protocol


class Shape(Protocol):
    def area(self) -> float: ...


class Square:
    def area(self):
        return 4.0


def total(shape: Shape):
    return shape.area()


total(Square())                       # pycheck: warning[type::annotation] `Square` is passed as `shape`, which is declared `Shape`.  Python/typing: Square is a Shape


def make() -> Shape:                  # pycheck: warning[type::annotation] `make` returns `Square`, but is declared to return `Shape`.  It fits
    return Square()


current: Shape = Square()             # pycheck: warning[type::annotation] `Square` is assigned to a name declared `Shape`.  It fits


class Sized(abc.ABC):
    @classmethod
    def __subclasshook__(cls, other):
        return hasattr(other, "__len__")


class Bag:
    def __len__(self):
        return 0


def count(thing: Sized):
    return len(thing)


print(isinstance(Bag(), Sized))       # Python: True
count(Bag())                          # pycheck: warning[type::annotation] `Bag` is passed as `thing`, which is declared `Sized`.  Python: isinstance is True
