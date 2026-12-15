# A value that may be either of two functions is called, and the argument does not suit either.
# For one that is proven. The other is a generator, whose body does not run until it is gone
# through (6.2.9): the call itself does not fail, so it is not proven to, whichever of the two
# is looked at first.
import sys

odd = len(sys.argv) % 2 == 1


class Empty(object):
    pass


def eager(p):
    return p.missing


def lazy(p):
    yield p.missing


first = eager if odd else lazy
first(Empty())

second = lazy if odd else eager
second(Empty())
