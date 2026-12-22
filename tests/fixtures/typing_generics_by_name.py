# `Sequence`, `Iterable` and the rest, imported from `typing` by name, are read in annotations as
# `typing` describes them (by what a value has), as when written `typing.Sequence`: `None`,
# which has no `__iter__`, does not fit one. So too through a method of a declared object, whose
# arguments are checked against what its parameters are declared to be.
import collections.abc
import typing
from typing import Iterable, Optional, Sequence


def take(a: Sequence[int], b: typing.Sequence[int], c: collections.abc.Sequence[int], d: Iterable[int]) -> None:
    pass


take(None, None, None, None)


class Sender:
    def send(self, files: Sequence[int]) -> None:
        for file in files:
            print(file)

    def send_later(self, files: Optional[list[int]] = None) -> None:
        self.send(files)


def send_from(sender: Sender, files: Optional[list[int]] = None) -> None:
    sender.send(files=files)
