# A test changes nothing a name holds: it says which values reach each branch. Taking an
# annotation on trust, a branch where a value is what its annotation says it is not (`c is None`
# with `c: Item`) is one only an untrue annotation reaches. Inside, the value is what the test
# says; where the branch joins another, it is what it was before the test.
from typing import Callable, Optional


class Item:
    def size(self) -> int:
        return 1


def joined_after_if(item: Item) -> None:
    if item is None:
        reveal_type(item)
    reveal_type(item)


def asserted(item: Item, handler: Callable[[int], bool]) -> None:
    assert item is None or isinstance(item, Item)
    reveal_type(item)
    assert handler is None or callable(handler)
    reveal_type(handler)


def either_side(item: Item) -> None:
    if item is None or item.size() > 1:
        reveal_type(item)
    reveal_type(item)


def declared_optional(item: Optional[Item]) -> None:
    # `None` is one of what the annotation says: kept.
    if item is None:
        pass
    reveal_type(item)


def rebound(item: Item) -> None:
    if item is None:
        item = None
    reveal_type(item)
