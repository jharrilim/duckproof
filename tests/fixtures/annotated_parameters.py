# Inside its own body, a parameter is what its annotation declares (PEP 484), taken on trust:
# Python does not enforce it, so what is found only by relying on it is a warning. What the body
# requires of the argument, whatever is declared, is worked out as before, and is an error where
# a call does not provide it.
from typing import Dict, List, Literal, Optional, Union


class Writer:
    limit = 10

    def __init__(self, name: str) -> None:
        self.name = name
        self.sent = 0

    def write(self, data: bytes) -> int:
        self.sent += 1
        return self.sent

    async def drain(self) -> None:
        self.sent = 0


class Loud(Writer):
    def shout(self) -> str:
        return self.name.upper()


def wrong_calls(writer: Writer):
    reveal_type(writer)
    reveal_type(writer.limit)
    writer.write()
    writer.write(b"a", b"b")
    writer.writes(b"a")
    writer.name.uper()
    return writer.write(b"a")


async def dropped(writer: Writer):
    writer.drain()
    await writer.drain()


def optional(writer: Optional[Writer], other: Writer = None):
    reveal_type(writer)
    if writer is None:
        return None
    reveal_type(writer)
    writer.writes(b"a")
    if other is None:
        other = writer
    return other.write(b"a")


def collections(writers: List[Writer], by_name: Dict[str, Writer]):
    for writer in writers:
        writer.writes(b"a")
    for name, writer in by_name.items():
        name.uper()
        writer.writes(b"a")
    writers.add(1)


def numbers(n: int, s: str, either: Union[int, str]):
    n + s
    n.missing
    s.missing
    either.missing
    return n + 1


# What the body asks about, or changes, is no longer only what is declared.
def narrowed(writer: Writer, value: Union[int, str]):
    if isinstance(writer, Loud):
        writer.shout()
    if hasattr(writer, "extra"):
        writer.extra
    if isinstance(value, str):
        value.upper()
    writer = "other"
    writer.upper()


# Nothing is known of what an annotation that is not understood declares.
def not_known(a: "Missing", b: object, c: "Writer", *rest: int, **named: int):
    a.anything()
    b.anything
    c.writes(b"a")
    for n in rest:
        n.anything


# What the body requires is still what proves a call wrong.
def needs(writer: Writer):
    return writer.sent


needs(None)
needs(Writer("a"))


class Holder:
    def __init__(self, writer: Writer) -> None:
        self.writer = writer

    def keep(self, writer: Writer) -> None:
        def later():
            writer.writes(b"a")

        self.later = later
        for _ in range(2):
            writer.writes(b"b")


# Found with or without the annotation: said once, and proven.
def proven(writer: Writer):
    1 + "a"
    writer.write()


class Pool:
    writer: Optional[Writer]
    size: Union[int, str, None]

    def open(self) -> None:
        self.writer = Writer("pool")


def take(writer: Writer, size: int) -> None: ...


# A test says which of the declared things it is, for a name or for what it has.
def tested(pool: Pool, size: Union[int, str, None], flag: Union[str, Literal[True]], w: Writer):
    if isinstance(size, int) or size is None:
        reveal_type(size)
    else:
        reveal_type(size)
    if pool.writer is not None and isinstance(pool.size, int):
        take(pool.writer, pool.size)
    if not pool.writer:
        pool.open()
        pool.writer.write(b"a")
    if flag is True:
        flag = "default"
    reveal_type(flag)
    if isinstance(w, Loud):
        reveal_type(w)
    # The code is there for what the annotation does not say: nothing is known of it.
    if isinstance(w, str):
        reveal_type(w)
    take(pool.writer, 1)


# What is read again after a test of it is most likely what passed.
def read_again(writers: Dict[str, Writer]):
    if writers.get("a"):
        take(writers.get("a"), 1)
    take(writers.get("b"), 1)
