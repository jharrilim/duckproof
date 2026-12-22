import enum
import importlib
import sys
from typing import Protocol, final, runtime_checkable

import outcomes

# `plugin` may be imported here, and change `outcomes.exit` as it did in its own program: what the
# object holds is not known. Calling it still looks `__call__` up on its class (data model 3.3.10).
importlib.import_module(sys.argv[1])
outcomes.exit("done", 2)


# Declared `(f: _T) -> _T`, these give back the class they are handed.
@final
class Config:
    def option(self, name: str) -> str:
        return name


@enum.unique
class Color(enum.Enum):
    RED = 1


@runtime_checkable
class Closer(Protocol):
    def close(self) -> None: ...


reveal_type(Config)
reveal_type(Color)
reveal_type(Closer)
Config().option("a", "b")


# A method sets attributes under names not known: an object of the class may have any.
@final
class Call:
    def __init__(self, name: str, kwargs) -> None:
        self.__dict__.update(kwargs)
        self.name = name


class Recorder:
    def __init__(self) -> None:
        self.calls: "list[Call]" = []

    def getcalls(self, name: str) -> "list[Call]":
        return [call for call in self.calls if call.name == name]

    def reports(self, name: str):
        return [call.report for call in self.getcalls(name)]
