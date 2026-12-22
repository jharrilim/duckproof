# Past a `while` loop its test came out false (8.2), unless a `break` left it: a value the loop
# goes on replacing until it is not `None` is not `None` past it.
import random
import struct
from typing import Optional


def ping(data: Optional[bytes], pings: dict) -> None:
    while data is None or data in pings:
        data = struct.pack("!I", random.getrandbits(32))
    reveal_type(data)
    data.hex(1, 2, 3)


def first(data: Optional[bytes], stop: bool) -> None:
    while data is None:
        if stop:
            break
        data = b""
    reveal_type(data)
