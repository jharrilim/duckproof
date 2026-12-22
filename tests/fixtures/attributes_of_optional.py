# Reading an attribute from a value that may be `None` (3.3.2): `None` has only what every object
# has, so on the paths where it is `None` the read raises `AttributeError`, and where the code
# goes on, the attribute is what the other may be has. A method read so is called as that
# one's, and checked: the call fails whichever the value was.
from collections import deque
from io import BytesIO
from typing import Optional


class Buffer:
    def purge(self):
        return 1


class Reader:
    def __init__(self) -> None:
        self._buffer: Optional[BytesIO] = BytesIO()
        self._mine: Optional[Buffer] = Buffer()
        self._messages: Optional[deque] = None

    def go(self) -> None:
        reveal_type(self._mine.purge)
        self._buffer.seek(0, zz_bad=1)
        self._mine.purge(zz_bad=1)
        self._messages.remove(1, zz_bad=1)


def given(buf: Optional[BytesIO], mine: Optional[Buffer]) -> None:
    buf.seek(0, zz_bad=1)
    mine.purge(zz_bad=1)


def made(flag):
    found = Buffer() if flag else None
    found.purge(zz_bad=1)
