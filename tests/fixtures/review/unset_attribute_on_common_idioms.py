# `type::unset-attribute` (infer/names.rs `check_unset_attributes`) counts an attribute as set
# only through the first parameter of the class's own methods (`on_first.stores`), plain
# `setattr(self, "x", ...)`, or an assignment on something not named `self`. These legitimate
# shapes set the attribute and still get the warning:
#   - an alternative constructor: `self = cls.__new__(cls)` in a classmethod;
#   - a module-level function bound into the class body as a method;
#   - `object.__setattr__(self, ...)` in a class without its own `__setattr__`;
#   - `self._Base__x` read in a subclass of the class that wrote `self.__x`;
#   - the `autoassign` recipe: a decorator on `__init__` that `setattr`s each argument (the
#     class is not "decorated", and the method's own `dynamic` flag is not set).
#
# was: warning[type::unset-attribute] at lines 26, 37, 45, 55 and 80 (twice).
# Python:  prints "1 w 2 1" and "3".
import functools
import inspect


class Config:
    @classmethod
    def from_dict(cls, data):
        self = cls.__new__(cls)
        self.data = data
        return self

    def get(self, key):
        return self.data[key]


def _setup(self, name):
    self.name = name


class Widget:
    setup = _setup

    def label(self):
        return self.name


class Frozen:
    def __init__(self, v):
        object.__setattr__(self, "v", v)

    def value(self):
        return self.v


class Base:
    def __init__(self):
        self.__secret = 1


class Child(Base):
    def peek(self):
        return self._Base__secret


w = Widget()
w.setup("w")
print(Config.from_dict({"a": 1}).get("a"), w.label(), Frozen(2).value(), Child().peek())


def autoassign(init):
    names = list(inspect.signature(init).parameters)[1:]

    @functools.wraps(init)
    def wrapper(self, *args):
        for name, value in zip(names, args):
            setattr(self, name, value)
        init(self, *args)
    return wrapper


class Vector:
    @autoassign
    def __init__(self, x, y):
        pass

    def total(self):
        return self.x + self.y


print(Vector(1, 2).total())
