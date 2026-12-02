# Python 2: `raise E, V` makes `E()` when V is None, `E(*V)` when V is a tuple, and raises V
# as it is when it is already an `E`.
import sys


class Stop(Exception):
    def __init__(self):
        Exception.__init__(self, "stop")


class Mismatch(Exception):
    def __init__(self, expected, got):
        Exception.__init__(self, expected, got)


def halt():
    raise Stop, None


def check(expected, got):
    if expected != got:
        details = (expected, got)
        raise Mismatch, details


def recheck(expected, got):
    try:
        if expected != got:
            raise Mismatch(expected, got)
    except Mismatch, e:
        raise Mismatch, e, sys.exc_info()[2]
