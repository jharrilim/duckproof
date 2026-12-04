# A variable of a module of the standard library is what its stub declares it to be (`sep: str`,
# `sqlite_version_info: Final[tuple[int, int, int]]`), taken on trust, or the value written out
# for a constant (`INFO: Final = 20`). Before, all of them were unknown, and so was an object
# of a class with one of them as a class attribute, once the object read it: peewee's
# `SqliteDatabase` sets `server_version` from `sqlite3.sqlite_version_info`.
import logging
import os
import sqlite3
import sys

reveal_type(sqlite3.sqlite_version_info)
reveal_type(logging.INFO)
reveal_type(os.sep)
reveal_type(sys.platform)
reveal_type(sys.argv)

from os import linesep

reveal_type(linesep)


class Handler(object):
    level = logging.INFO

    def __init__(self, name):
        self.name = name
        self.threshold = self.level + 10


handler = Handler("console")
reveal_type(handler.name)
reveal_type(handler.threshold)


# What a stub declares is not proven: what is found from it is a warning.
os.sep.joinx(["a", "b"])  # warning: `str` has no attribute `joinx`


# `typing` declares forms for annotations, which are read by their names, not as values.
from typing import Optional


def lookup(key: Optional[str]):
    reveal_type(key)
