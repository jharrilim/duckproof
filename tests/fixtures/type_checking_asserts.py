# `if TYPE_CHECKING:` is not run (Library Reference, `typing.TYPE_CHECKING`), but an `assert` in
# it tells type checkers what holds there, as an annotation does: a warning, which rests on what
# is declared, takes it so. An error does not: when the program runs, nothing checks it.
from typing import TYPE_CHECKING, Optional


class Writer:
    def __init__(self) -> None:
        self.buffer: Optional[bytes] = None

    def write(self, chunk: bytes) -> None:
        pass

    def flush(self) -> None:
        buffer = self.buffer
        if TYPE_CHECKING:
            assert buffer is not None
        self.write(buffer)

    def flush_unchecked(self) -> None:
        self.write(self.buffer)


def run(flag) -> None:
    value = "text" if flag else None
    if TYPE_CHECKING:
        assert value is not None
    # Not declared: what the program has here may be `None`, as Python runs it.
    reveal_type(value)


class Named:
    # Declared for type checkers only: what the attribute holds, as if written outside the block.
    if TYPE_CHECKING:
        label: str

    def __init__(self, label) -> None:
        self.label = label

    def show(self) -> None:
        reveal_type(self.label)
