# Whatever decorates a method, its body is given the object it is called on first (3.3.2.2), but for
# `classmethod`, which gives it the class, and `staticmethod`, which gives it nothing.
import contextlib
import functools


class Pool:
    def take(self, name): ...

    async def close(self): ...


def traced(name):
    def decorate(function):
        @functools.wraps(function)
        def inner(*args, **kwargs):
            return function(*args, **kwargs)

        return inner

    return decorate


def field_validator(function): ...


class Client:
    def __init__(self, size):
        self.pool = Pool()
        self.size = size

    def look(self, name):
        return name

    @property
    def first(self):
        reveal_type(self)
        self.look()
        return self.pool.take()

    @first.setter
    def first(self, value):
        self.look(1, 2)
        self.pool.take(1, 2)

    @functools.cached_property
    def kept(self):
        self.look()
        return self.pool.take()

    @contextlib.contextmanager
    def held(self):
        self.look()
        self.pool.take()
        yield

    @traced("a")
    def followed(self):
        self.look()
        self.pool.take()

    @traced("a")
    async def later(self):
        self.pool.close()

    @field_validator
    def unseen(self):
        self.look()
        self.pool.take()

    @classmethod
    def make(cls, size):
        reveal_type(cls)
        cls.make()
        made = cls()
        reveal_type(cls(1))
        return cls(size)

    @classmethod
    @traced("a")
    def make_traced(cls):
        cls.make()

    @staticmethod
    def fixed(self):
        reveal_type(self)
        self.look()

    # Not said to be what it is by any name.
    @field_validator
    def other(value):
        reveal_type(value)

    def __init_subclass__(cls, **kwargs):
        reveal_type(cls)


class Sub(Client):
    def __init__(self):
        super().__init__(1)

    @property
    def second(self):
        return super().look()

    @classmethod
    def make(cls):
        return super().make()


# Reading the class says only what its methods are: one that inherits from it may have more, and
# other values.
class Kept:
    kind = None

    def __init__(self, held):
        self.held = held

    def look(self, name):
        return name

    @classmethod
    def ask(cls):
        reveal_type(cls.kind)
        reveal_type(cls.more)
        reveal_type(hasattr(cls, "more"))
        reveal_type(super().more)
        return cls.ask_further(1)

    @classmethod
    def ask_further(cls):
        return cls.more

    # What a property needs of the class is certain.
    @property
    def wrong(self):
        return self.look()


# Only named as the standard library's are: what these give the body is not known, so what is found
# is not proven. The standard library's own are known under any name.
from contextlib import contextmanager as managed

from unseen_library import cached_property, contextmanager, lazy


class Named:
    def look(self, name):
        return name

    @cached_property
    def a(self):
        self.look()

    @contextmanager
    def b(self):
        self.look()
        yield

    @managed
    def c(self):
        self.look()
        yield

    @lazy
    def d(self):
        return 1

    @d.setter
    def d(self, value):
        self.look()
