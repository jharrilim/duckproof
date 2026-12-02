# Narrowing comes from the right operand of `and` and `or` too.
import sys

flag = len(sys.argv) > 5


def b(x, verbose):
    if verbose and x is not None:
        return x.name
    return 0


def c(x, verbose):
    if verbose and x:
        return x.name
    return 0


def e(x, verbose):
    if not verbose or x is None:
        return 0
    return x.name


def w(x, verbose):
    while verbose and x is not None:
        return x.name
    return 0


reveal_type(b(None, flag))
reveal_type(c(None, flag))
reveal_type(e(None, flag))
reveal_type(w(None, flag))
