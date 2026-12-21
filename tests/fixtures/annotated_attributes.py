# In a method, `self` is an object of the class (3.2, "Instance methods"), so an attribute holds
# what the class says it does: in so many words (`name: T`, `self.name: T`, PEP 526), or by giving
# it only what an annotated parameter was given (`self.name = name`).
from typing import List, Optional


class Socket:
    def __init__(self, writer: "Writer", name: str, retries: Optional[int] = None) -> None:
        self.writer = writer
        self.name = name
        self.retries = retries
        self.waiting: List[Writer] = []
        self.untyped = name.strip()

    async def send(self):
        reveal_type(self)
        reveal_type(self.writer)
        self.writer.drain()
        await self.writer.drain()
        self.writer.write()
        self.name.uper()
        # Worked out from what `name` is declared to be: a `str`.
        self.untyped.anything

    def count(self):
        reveal_type(self.retries)
        if self.retries is None:
            return 0
        reveal_type(self.retries)
        return self.retries + 1

    def each(self):
        for writer in self.waiting:
            writer.writes(b"a")

    # What a method gives it is what it holds from there.
    def replaced(self):
        self.waiting = None
        reveal_type(self.waiting)


# Defined after what names it: the methods run once the module has.
class Writer:
    def write(self, data: bytes) -> int:
        return len(data)

    async def drain(self) -> None: ...


class Loud(Socket):
    async def shout(self):
        self.writer.drain()


# Through an annotated parameter too.
async def through(socket: Socket):
    socket.writer.drain()
    socket.writer.writes(b"a")


# Given something else as well, it may hold that too.
class Either:
    kind = None

    def __init__(self, writer: Writer, other: Writer, kind: Writer, set_outside: Writer) -> None:
        if other is None:
            other = Writer()
        self.writer = writer
        self.other = other
        self.kind = kind
        self.set_outside = set_outside

    def close(self):
        self.writer = None

    def look(self):
        reveal_type(self.writer)
        reveal_type(self.other)
        reveal_type(self.kind)
        reveal_type(self.set_outside)


def change(either):
    either.set_outside = 1


class Base:
    def __init__(self, writer: Writer) -> None:
        self.writer = writer

    def look(self):
        reveal_type(self.writer)


# An object of the class may be of this one.
class Sub(Base):
    def reset(self):
        self.writer = 1


class Asked:
    def __init__(self, writer: Optional[Writer]) -> None:
        self.writer = writer

    def opened(self):
        if self.writer:
            return self.writer.write(b"a")
        self.open()
        return self.writer.write(b"a")

    def open(self):
        self.writer.write(b"a")

    # Not called on an object of the class.
    @classmethod
    def made(cls):
        return cls.writer

    @staticmethod
    def alone(writer):
        return writer.writer


# A name private to the class is kept under another (6.2.1).
class Private:
    def __init__(self, writer: Writer) -> None:
        self.__writer = writer

    def look(self):
        self.__writer.writes(b"a")
        return self.__writer


# What `self` lacks may be there in a class that is yet to inherit from this one: for
# `type::unset-attribute` to say, which knows of mixins.
class WriterMixin:
    def __init__(self, writer: Writer) -> None:
        self.writer = writer

    def look(self):
        self.writer.write(b"a")
        return self.execute()


def take(name: str): ...


# A test of an attribute holds where it was written just before, for what an assignment
# expression bound (6.12), and for what is in a collection written out (6.10.2).
class Tested:
    def __init__(self, name: Optional[str], writer: Optional[Writer]) -> None:
        self.name = name
        self.writer = writer
        if self.name is not None:
            take(self.name)

    def walrus(self):
        if (writer := self.writer) is not None:
            self.writer = None
            writer.writes(b"a")

    def member(self):
        if self.name in ("a", "b"):
            take(self.name)
        take(self.name)
