# Where what a followed call gives cannot be worked out, it gives what the function is declared to
# return, taken on trust. What the body is seen to give stays as it is.
import asyncio
from typing import Any, Optional, TypeVar

from unseen_library import fetch, wrapped

T = TypeVar("T")


class Pool:
    def __init__(self):
        self.size = 1

    def take(self, name):
        return name

    async def close(self):
        return self.size


def make() -> Pool:
    return fetch()


def make_quoted() -> "Pool":
    return fetch()


def perhaps() -> Optional[Pool]:
    return fetch()


def one_path(flag) -> Pool:
    if flag:
        return Pool()
    return fetch()


def none_seen(flag) -> Optional[Pool]:
    if flag:
        return None
    return fetch()


def says_nothing() -> Any:
    return fetch()


def variable(x: T) -> T:
    return fetch(x)


def proven() -> Pool:
    return 5


def words() -> str:
    return fetch()


def several() -> list[Pool]:
    return fetch()


def generated() -> Pool:
    yield fetch()


async def later() -> Pool:
    return await fetch()


@wrapped
def hidden() -> Pool:
    return fetch()


reveal_type(make())
reveal_type(make_quoted())
reveal_type(perhaps())
reveal_type(one_path(fetch()))
reveal_type(none_seen(fetch()))
reveal_type(says_nothing())
reveal_type(variable(1))
reveal_type(proven())
reveal_type(words())
reveal_type(several())
reveal_type(generated())
reveal_type(hidden())

make().take()
make().take(1, colour=2)
make().take(1)
words().take(1)


async def waits():
    reveal_type(await later())
    (await later()).take()
    kept = later()
    (await kept).take()
    make().close()
    await make().close()


asyncio.run(waits())


class Entered:
    def __enter__(self) -> Pool:
        return fetch()

    def __exit__(self, *exc):
        return None

    def __getitem__(self, key) -> Pool:
        return fetch()

    def __call__(self) -> Pool:
        return fetch()


with Entered() as entered:
    entered.take()
Entered()[1].take()
Entered()().take()


class Holder:
    def __init__(self, held):
        self._held = held

    @property
    def pool(self) -> Pool:
        return self._held

    @property
    def maybe(self) -> Optional[Pool]:
        return self._held

    def made(self) -> Optional[Pool]:
        return self._held

    def uses(self):
        self.pool.take()
        self.pool.take(1)
        if self.maybe is not None:
            self.maybe.take(1)
        if self.maybe:
            self.maybe.take(1)
        if not self.maybe:
            return None
        self.maybe.take(1)
        return self.maybe.take(1)

    def tests_call(self):
        if self.made() is not None:
            self.made().take(1)
        if self.made():
            self.made().take(1)
        assert self.made() is not None
        self.made().take(1)


def through(holder: Holder):
    reveal_type(holder.pool)
    holder.pool.take()
    if holder.maybe is not None:
        holder.maybe.take(1)
    if not holder.maybe:
        return
    holder.maybe.take(1)
    if holder.made():
        holder.made().take(1)


holder = Holder(fetch())
reveal_type(holder.pool)
holder.pool.take()
if holder.maybe is not None:
    holder.maybe.take(1)
if holder.maybe and holder.maybe.size:
    holder.maybe.take(1)
if holder.made() is not None:
    holder.made().take(1)
# Never asked about.
holder.maybe.take(1)


# Part of what it gives is known, and the rest is declared.
def pair() -> tuple[Pool, Pool]:
    return fetch(), Pool()


reveal_type(pair())
pair()[0].take()


# What a declared object's own methods and special methods are declared to return.
class Session:
    def __enter__(self) -> Pool:
        raise NotImplementedError

    def __exit__(self, *exc):
        return None

    async def __aenter__(self) -> Pool:
        raise NotImplementedError

    async def __aexit__(self, *exc):
        return None

    def session(self) -> "Session":
        raise NotImplementedError

    def uses(self, other: "Session"):
        with self.session() as pool:
            pool.take()
        with other as pool:
            pool.take()

    async def awaits(self, other: "Session"):
        async with other as pool:
            pool.take()
            await pool.close()
            pool.close()


# A property may give something else each time, but once asked about, it is not said to be `None`.
def wants(pool: Pool):
    return pool.size


class Named:
    def __init__(self, held):
        self._held = held

    @property
    def maybe(self) -> Optional[Pool]:
        return self._held

    @maybe.setter
    def maybe(self, value):
        self._held = value

    def asked(self, other: "Named"):
        if self.maybe:
            wants(self.maybe)
        if other.maybe is None:
            other.maybe = Pool()
        wants(other.maybe)

    def asserted(self, other: "Named"):
        assert other.maybe is not None
        wants(other.maybe)

    def not_asked(self, other: "Named"):
        wants(other.maybe)
