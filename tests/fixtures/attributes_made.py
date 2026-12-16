# An attribute that methods give a new object, by calling a class, holds an object of that
# class in every method (3.3.1: calling a class gives an instance of it, unless it has a `__new__`
# or a metaclass that says otherwise).
import asyncio
import asyncio.locks as locks


class Pool:
    def __init__(self, size=1):
        self.size = size

    async def close(self): ...

    def take(self, name: str): ...


class Client:
    def __init__(self, name):
        self.pool = Pool(3)
        self.ready = asyncio.Event()
        self.lock = locks.Lock()
        self.title = str(name)
        self.kept = list(name)

    def reset(self):
        self.pool = Pool()

    async def stop(self):
        reveal_type(self.pool)
        reveal_type(self.ready)
        reveal_type(self.lock)
        reveal_type(self.title)
        # What is in it is not said.
        reveal_type(self.kept)
        self.pool.close()
        self.ready.wait()
        self.pool.take(1)
        self.pool.closed()
        self.title.uper()
        await self.pool.close()


# Through an object declared to be of the class too.
async def through(client: Client):
    client.pool.close()


class Quiet(Client):
    async def stop(self):
        self.pool.close()


# Given something else as well, it is one or the other; given something not known, it is not known.
class Other:
    async def close(self): ...


def make():
    return Pool()


class Mixed:
    def __init__(self, pool):
        self.either = Pool()
        self.perhaps = None
        self.given = Pool()
        self.called = make()
        self.outside = Pool()
        self.gone = Pool()
        self.counted = Pool()

    def change(self, pool):
        self.either = Other()
        self.perhaps = Pool()
        self.given = pool
        del self.gone
        self.counted += 1

    async def look(self):
        reveal_type(self.either)
        reveal_type(self.perhaps)
        reveal_type(self.given)
        reveal_type(self.called)
        reveal_type(self.outside)
        reveal_type(self.gone)
        reveal_type(self.counted)


def swap(mixed):
    mixed.outside = 1


# The name means something else in the function, or the class makes something else.
class Maker:
    def __new__(cls):
        return 1


class Meta(type):
    def __call__(cls):
        return 1


class Made(metaclass=Meta):
    pass


class Shade: ...


def local():
    class Shade:
        pass

    class Holder:
        def __init__(self):
            self.pool = Shade()

        def look(self):
            reveal_type(self.pool)

    return Holder


class Hidden:
    def __init__(self, Pool):
        self.pool = Pool()
        self.maker = Maker()
        self.made = Made()

    def look(self):
        reveal_type(self.pool)
        reveal_type(self.maker)
        reveal_type(self.made)


# With an annotated parameter as the other way it is set, either.
class Default:
    def __init__(self, pool: Pool) -> None:
        self.pool = pool

    def reset(self):
        self.pool = Other()

    async def look(self):
        reveal_type(self.pool)
        self.pool.close()


# Where methods set an attribute a method is named after, that is what is read (3.3.2).
class Strategy:
    def __init__(self, fast):
        self.pool = Pool()
        if fast:
            self.fetch = self.fetch_fast

    async def look(self):
        reveal_type(self.fetch)
        self.fetch()
        self.pool.close()

    async def fetch(self): ...

    def fetch_fast(self): ...


# The object a method of a mixin runs on is of a class with other bases, where `super()` goes on
# to (builtin `super`).
class Mixin:
    def __init__(self):
        self.pool = Pool()

    def open(self):
        self.pool.take("a")
        super().open()
        super().opened()


class Plain:
    def open(self): ...


class Whole(Mixin, Plain):
    pass
