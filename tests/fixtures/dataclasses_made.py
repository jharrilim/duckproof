# `@dataclass` makes an `__init__` from the fields the class body declares, in order: each a
# parameter with its default, kept on the object, then `__post_init__` is called if the class
# defines it. A field declared with `field(...)` takes its default from `default=` (and the
# class holds that), or is made by `default_factory`, or is left out of `__init__` with
# `init=False`. `KW_ONLY` and `kw_only=True` make fields keyword-only. Before, the decorator
# gave something not known, and so did the class and everything made from it.
from dataclasses import KW_ONLY, InitVar, dataclass, field
import dataclasses
from typing import ClassVar, List


@dataclass
class Point:
    x: int
    y: int = 0
    tags: List[str] = field(default_factory=list)
    origin: ClassVar[str] = "o"

    def norm(self):
        return self.x * self.x + self.y * self.y


p = Point(1, 2)
reveal_type(p)
reveal_type(p.norm())
reveal_type(Point.origin)
Point(1, 2, [], 4)
Point(z=1)
Point()


@dataclasses.dataclass(frozen=True)
class Pair:
    a: str
    _: KW_ONLY
    b: str = "b"


reveal_type(Pair("a").b)
Pair("a", "b")


@dataclass
class Options:
    name: str
    count: int = field(default=3)
    seen: list = field(default_factory=list, init=False)
    scale: InitVar[int] = 1

    def __post_init__(self, scale):
        self.total = self.count * scale


options = Options("x", scale=2)
reveal_type(options.total)
reveal_type(Options.count)
Options("x", seen=[])


# Its own `__init__` is kept.
@dataclass
class Own:
    value: int

    def __init__(self):
        self.value = 0


reveal_type(Own().value)


# One whose base is a dataclass too: the fields of the base come first, and are not written
# out here.
@dataclass
class Point3(Point):
    z: int = 0


reveal_type(Point3(1))
