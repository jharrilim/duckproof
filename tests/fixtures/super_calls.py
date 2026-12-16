# Calls through `super()` that no class the object may be of has a method for: each raises `TypeError`
# when it is made (confirmed with Python), whether or not anything here makes it.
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

class C5(Base):
    def __init__(self):
        super().__init__()



class C6(Base):
    def __init__(self):
        super().__init__("a", 2, 3)



class C7(Base):
    def __init__(self):
        super().__init__("a", other=1)



class C8(Base):
    def __init__(self):
        super(C8, self).__init__("a", other=1)



class C10(Empty):
    def __init__(self):
        super().__init__()



class C12(Holder[int]):
    def __init__(self):
        super().__init__(1, 2)



class C15(Exception):
    def __init__(self):
        super().__init__("a", other=1)



class C17(ImportError):
    def __init__(self):
        super().__init__("a", other="b")



class C19(threading.Thread):
    def __init__(self):
        super().__init__(other=1)



class C21(logging.Handler):
    def __init__(self):
        super().__init__(10, 20)



class C24(dict):
    def __init__(self):
        super().__init__([], [])



class C27(list):
    def __init__(self):
        super().__init__([1], [2])



class C28(list):
    def __init__(self):
        super().__init__(other=1)



class C30(collections.OrderedDict):
    def __init__(self):
        super().__init__([], [])



class C32(Base, Exception):
    def __init__(self):
        super().__init__("a", other=1)



class C34(Base):
    def __init__(self):
        self.name = "a"

    def show(self):
        return super().show()



class C35(Base):
    def __init__(self):
        self.name = "a"

    def show(self):
        return super().show(1, 2)



class C37(Base):
    def __init__(self):
        self.name = "a"

    def show(self):
        return super().show(other=1)



class C38(Base):
    def __init__(self):
        self.name = "a"

    def plain(self):
        return super().plain(1)



class C39(Abstract):
    def __init__(self):
        self.name = "a"

    def show(self):
        return super().show(1, 2)
