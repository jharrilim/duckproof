import typing
from lib.typing import describe

T = typing.TypeVar("T")


def show(x):
    return describe(x)
