# An object handed to code that is not followed may have what it holds changed there, but not,
# short of assigning `__class__`, which class it is of: a method called on it is still the one its
# class has, and a call that method does not take is a warning.
import importlib

from somewhere import keep

from .sentinel import MISSING, NOT_ANY


class Box:
    def put(self, item) -> None:
        pass


def handed_on():
    box = Box()
    keep(box)
    reveal_type(box)
    box.put(1, 2)


# A name annotated `Any` fits every annotation, as its author says: the sentinel idiom.
class Client:
    def __init__(self) -> None:
        self.token: str = MISSING
        self.other: str = NOT_ANY


def needs_str(value: str) -> str:
    return value


needs_str(MISSING)


# `__import__` reads `globals` only for the package a relative name is in, and ignores `locals`:
# the module's names are not handed on.
LIMIT = 3


def load(name):
    __import__(f"pkg.{name}", globals(), locals(), [])
    reveal_type(LIMIT)
    return importlib


def after_load():
    reveal_type(LIMIT)
