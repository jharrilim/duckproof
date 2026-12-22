# Annotations written with what `typing` keeps for the classes of `collections` (`Deque`,
# `DefaultDict`, PEP 585), wrapped in a qualifier (`Final`, `ClassVar`, `Annotated`: PEP 591,
# 526, 593), or naming another builtin class (`bytes`, `complex`): each says what it holds.
import collections
import typing
from typing import ClassVar, Counter, DefaultDict, Deque, Final, Optional

from typing_extensions import Annotated


class Holder:
    created: ClassVar[int] = 0

    def __init__(self, items) -> None:
        self.pending: Deque[bytes] = collections.deque()
        self.quoted: "typing.Deque[int]" = collections.deque()
        self.groups: DefaultDict[str, list] = collections.defaultdict(list)
        self.counts: Counter[str] = collections.Counter()
        self.seen: Final[list[int]] = []
        self.size: Annotated[int, "bytes"] = 0
        self.maybe: Optional[Deque[int]] = None
        self.raw: bytes = items
        self.ratio: complex = items

    def use(self):
        reveal_type(self.pending)
        reveal_type(self.quoted)
        reveal_type(self.groups)
        reveal_type(self.counts)
        reveal_type(self.seen)
        reveal_type(self.size)
        reveal_type(self.maybe)
        reveal_type(self.raw)
        reveal_type(self.ratio)
        reveal_type(Holder.created)
        self.pending.appendleft(b"x", 1)
        self.seen.append(1, 2)
        self.raw.decode("utf-8", "strict", 3)
