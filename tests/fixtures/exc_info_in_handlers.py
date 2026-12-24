# `sys.exc_info()` while an `except` handler runs, in it or in what it calls, gives the exception
# it handles (Library Reference, `sys.exc_info`): none of the three is `None`. A function defined
# in the handler runs later, when none may be.
import sys


def describe():
    return sys.exc_info()


try:
    int(sys.argv[0])
except Exception:
    a, b, c = sys.exc_info()
    reveal_type(b)
    reveal_type(describe())

    def later():
        reveal_type(sys.exc_info())

reveal_type(sys.exc_info())
