# A value annotated `Callable[[A, B], R]` (PEP 484, `typing.Callable`) is declared to be a
# callable taking an `A` and a `B`, by position, and giving an `R`. A call through it is checked
# against that, as a warning: Python does not enforce the annotation.
from typing import Any, Awaitable, Callable, Optional

App = Callable[[dict, int], Awaitable[None]]


def plain(handler: Callable[[int], int], anything: Callable[..., int], bare: Callable) -> None:
    handler(1, 2)
    handler(value=1)
    handler(1)
    reveal_type(handler(1))
    # `...` says nothing of the arguments; `Callable` alone, nothing of either.
    anything(1, 2, 3)
    bare(1, 2)
    reveal_type(anything())
    # Arguments unpacked from something not known may be any number.
    args = list(range(int(input())))
    handler(*args)


class Middleware:
    def __init__(self, app: App, on_done: Optional[Callable[[int, str], Any]] = None, pause: Callable[[], Any] = lambda: None) -> None:
        self.app = app
        self.on_done = on_done
        self.pause = pause

    async def run(self) -> None:
        reveal_type(self.app)
        await self.app({}, 1, 2)
        await self.app({}, 1)
        if self.on_done is not None:
            self.on_done(1)
            self.on_done(1, "a")
        self.pause(3)
        self.pause()


# An attribute given a parameter where a test around the assignment rules out `None` holds what
# is left of what the parameter is declared to be.
class Item:
    pass


class Runner:
    def __init__(self, afunc: Optional[Callable[[int], int]] = None, item: Optional[Item] = None, other: Optional[Item] = None) -> None:
        if afunc is not None:
            self.afunc = afunc
        if item:
            self.item = item
        if other is None:
            pass
        else:
            self.other = other

    def run(self) -> None:
        reveal_type(self.afunc)
        reveal_type(self.item)
        reveal_type(self.other)
        self.afunc()
