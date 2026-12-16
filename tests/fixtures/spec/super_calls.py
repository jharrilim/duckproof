# What calling a method through `super()` takes (Library Reference, `super`; 3.3.2.4): the method of the
# first class after this one, in the order of the object's own class, that has the name. Which that
# is depends on the object, which may be of a class that inherits from others besides.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import collections
import logging
import threading
from abc import ABC, abstractmethod
from typing import Generic, TypeVar

T = TypeVar("T")


class Base:
    def __init__(self, name, size=1):
        self.name = name

    def show(self, width):
        return width

    def plain(self):
        pass


class Empty(Base):
    pass


class Abstract(ABC):
    def __init__(self, name):
        self.name = name

    @abstractmethod
    def show(self, width): ...


class Holder(Generic[T]):
    def __init__(self, item):
        self.item = item


class C1(Base):
    def __init__(self):
        super().__init__("a")


C1()


class C2(Base):
    def __init__(self):
        super().__init__("a", 2)


C2()


class C3(Base):
    def __init__(self):
        super().__init__("a", size=2)


C3()


class C4(Base):
    def __init__(self):
        super(C4, self).__init__("a")


C4()


class C9(Empty):
    def __init__(self):
        super().__init__("a")


C9()


class C11(Holder[int]):
    def __init__(self):
        super().__init__(1)


C11()


class C13(Exception):
    def __init__(self):
        super().__init__()


C13()


class C14(Exception):
    def __init__(self):
        super().__init__("a", 1)


C14()


class C16(ImportError):
    def __init__(self):
        super().__init__("a", name="b")


C16()


class C18(threading.Thread):
    def __init__(self):
        super().__init__(name="a", daemon=True)


C18()


class C20(logging.Handler):
    def __init__(self):
        super().__init__(10)


C20()


class C22(dict):
    def __init__(self):
        super().__init__(a=1)


C22()


class C23(dict):
    def __init__(self):
        super().__init__([("a", 1)], b=2)


C23()


class C25(list):
    def __init__(self):
        super().__init__()


C25()


class C26(list):
    def __init__(self):
        super().__init__([1])


C26()


class C29(collections.OrderedDict):
    def __init__(self):
        super().__init__(a=1)


C29()


class C31(Base, Exception):
    def __init__(self):
        super().__init__("a")


C31()


class C33(Base):
    def __init__(self):
        self.name = "a"

    def show(self):
        return super().show(1)


C33().show()


class C36(Base):
    def __init__(self):
        self.name = "a"

    def show(self):
        return super().show(width=1)


C36().show()


class C40(Abstract):
    def __init__(self):
        self.name = "a"

    def show(self):
        return super().show(1)


C40().show()


# --- The object may be of a class that puts another in between.
class Left(Base):
    def __init__(self):
        super().__init__("a", other=1)


class Right(Base):
    def __init__(self, name, other):
        super().__init__(name)


class Both(Left, Right):
    pass


reveal_type(Both().name)  # expect: Literal["a"]


class Alone:
    def __init__(self):
        super().__init__("a")


class WithBase(Alone, Base):
    pass


reveal_type(WithBase().name)  # expect: Literal["a"]


# One of the standard library in between.
class Before(Base):
    def __init__(self):
        super().__init__("a")


class Named:
    def __init__(self, *, daemon):
        super().__init__()
        self.was = daemon


class Run(Named, threading.Thread):
    def __init__(self):
        super().__init__(daemon=True)


reveal_type(Run().was)  # expect: Literal[True]


# --- What the object has of its own is not looked at, nor what its class has.
class Own(Base):
    def __init__(self):
        super().__init__("a")
        self.show = lambda: 1

    def ask(self):
        return super().show(2)


class Other(Base):
    def __init__(self):
        super().__init__("a")

    def show(self):
        return super().show(3)


reveal_type(Own().ask())  # expect: Literal[2]
reveal_type(Other().show())  # expect: Literal[3]


# --- Through a nested function, and given the class and the object.
class Nested(Base):
    def __init__(self):
        super().__init__("a")

    def show(self):
        def inner():
            return super(Nested, self).show(4)

        return inner()


reveal_type(Nested().show())  # expect: Literal[4]


# --- A static method and a class method take no object.
class Makes:
    @staticmethod
    def fixed(a):
        return a

    @classmethod
    def made(cls, a):
        return a


class Sub(Makes):
    def fixed(self):
        return super().fixed(5)

    def made(self):
        return super().made(6)


reveal_type(Sub().fixed())  # expect: Literal[5]
reveal_type(Sub().made())  # expect: Literal[6]
