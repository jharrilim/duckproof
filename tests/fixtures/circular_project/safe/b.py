from typing import TYPE_CHECKING

from safe.a import helper

if TYPE_CHECKING:
    from safe.a import LATE  # would fail if it ran, with `a` imported first


def late():
    return helper
