# Where `callable(x)` is true, `x` is callable (3.3.6): if what it is declared to be is not, it is
# an object of a subclass that defines `__call__`, which fits `Callable`; and it is not `None`,
# whose class has no subclasses.
from typing import Callable, Optional


def wrap(func: Callable) -> Callable:
    return func


def endpoint(path: Optional[str] = None) -> Callable:
    if callable(path):
        return wrap(path)
    return wrap(print)


def handler(given: Optional[Callable]) -> Callable:
    if callable(given):
        return wrap(given)
    return wrap(print)
