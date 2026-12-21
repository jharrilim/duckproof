# Files: `IO`, `TextIO` and `BinaryIO` of `typing`, the classes of `io`, and what `open` gives.
import io
import sys
import tempfile
import typing
from pathlib import Path
from typing import IO, Any, BinaryIO, Optional, TextIO, Union

from unseen import fetch


def declared(
    text: IO[str],
    out: TextIO,
    raw: BinaryIO,
    qualified: "typing.IO[bytes]",
    perhaps: Optional[TextIO],
    either: Union[str, IO[Any]],
    wrapper: io.TextIOWrapper,
    base: io.IOBase,
):
    reveal_type(text)
    reveal_type(text.read())
    reveal_type(raw.read())
    reveal_type(qualified)
    reveal_type(wrapper)
    text.write("a", "b")
    out.flush(now=True)
    raw.read(1, 2)
    wrapper.close(1)
    # On Python 3.12 and later, with a size.
    base.read(1)
    base.read(1, 2)
    if perhaps is not None:
        perhaps.write()
    if not isinstance(either, str):
        either.close(1)
    for line in out:
        reveal_type(line)
    with text as opened:
        reveal_type(opened)
    # What it may have besides is not said: `sys.stdout` is an `io.TextIOWrapper`.
    out.reconfigure(encoding="utf-8")


# A class with a metaclass that leaves calling it to `type` (`ABCMeta`) makes objects of it.
reveal_type(io.StringIO())
reveal_type(io.StringIO("x").getvalue())
io.StringIO("x").getvalue(1)
sys.stderr.write("a", "b")

# What the mode says it opens.
reveal_type(open("a"))
reveal_type(open("a", "rb"))
reveal_type(open("a", mode="wb"))
reveal_type(open("a", encoding="utf-8"))
reveal_type(Path("a").open("rb"))
reveal_type(tempfile.TemporaryFile("w"))
# One not known, or given a mode not known.
reveal_type(open("a", fetch()))
reveal_type(open(fetch()))

with open("a") as file:
    reveal_type(file)
    file.write("a", "b")


class Kept:
    def __init__(self, out: Optional[TextIO] = None):
        self.out = out
        self.buffer = io.BytesIO()

    def show(self):
        if self.out:
            self.out.write("a", "b")
        self.buffer.write(b"a", b"b")


# Any object with the methods called will do where a file is declared.
class Writer:
    def write(self, text):
        return len(text)


def writes(out: TextIO):
    out.write("a")


writes(Writer())
