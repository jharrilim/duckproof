# Methods reached through an object only declared to be of its class: it may be of a subclass,
# so each call is checked against what this class defines, as a warning, and not followed.
import contextlib
import os
from abc import abstractmethod
from pathlib import Path


class Store:
    def __init__(self, root) -> None:
        self.groups = {}
        for name in os.listdir(root):
            self._add(name)
        # `_add` was handed the object: what it holds may have changed (3.2).
        reveal_type(self.groups)

    def _add(self, name):
        self.groups[name] = name

    @staticmethod
    @abstractmethod
    def parameter_format() -> str:
        pass

    def param(self, idx: int) -> str:
        # A static method (3.3.2.2): checked, and what it is declared to return, not its body.
        reveal_type(self.parameter_format())
        self.parameter_format(zz_bad=1)
        return self.parameter_format().format(idx)

    @classmethod
    def build(cls) -> None:
        print(cls)

    @classmethod
    def make(cls):
        # An object a class method makes is of its class, or of a subclass.
        made = cls(".")
        made.param(1, 2)
        return made


def use(store: Store) -> None:
    store.build(zz_bad=1)
    store.parameter_format(zz_bad=1)


def clean(lock: Path) -> None:
    # `contextlib.suppress(OSError)` swallows `OSError`, not the `TypeError` of a wrong call.
    with contextlib.suppress(OSError):
        lock.unlink(zz_bad=1)
