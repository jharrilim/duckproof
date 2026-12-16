# `Generic[T]` gives a class nothing but `__dunder__` names, and `C[int]` stands for `C` where it is
# a base or is called (3.3.3.2), so what is certain to fail with any class is with these.
from typing import Generic, TypeVar

T = TypeVar("T")


class Stream(Generic[T]):
    def __init__(self, name):
        self.name = name

    def put(self, item): ...

    async def close(self): ...


class Numbers(Stream[int]):
    async def stop(self):
        self.close()


Stream("a").put()
Numbers("a").put(1, 2)
Numbers("a").gone
Numbers()
Stream[int]()


class Empty(Generic[T]):
    pass


Empty(1)
# `Generic` has this one on some versions.
Empty._is_protocol
