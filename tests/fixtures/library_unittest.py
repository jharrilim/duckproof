# What the library modules declare of `functools` and `unittest`: what each decorator returns,
# and that none of them calls, keeps or changes what it is given beyond that.
import functools
import os
import unittest


def logged(func):
    @functools.wraps(func)
    def inner(*args):
        return func(*args)

    return inner


@logged
def add(a, b):
    return a + b


# `wraps` returns the wrapper: calling it calls `add`.
reveal_type(add(1, 2))

counts = {"runs": 0}


class Counter(object):
    def __init__(self):
        self.value = 0


shared = Counter()


# Skipped or not, the class is itself: decorating it hands it to nothing.
@unittest.skipIf(os.environ.get("SKIP"), "skipped on request")
class MaybeSkipped(unittest.TestCase):
    def test_counts(self):
        shared.value += 1


reveal_type(MaybeSkipped)
reveal_type(shared.value)


@unittest.skipUnless(True, "always runs")
class Runs(unittest.TestCase):
    def test_nothing(self):
        pass


reveal_type(Runs)


@unittest.skip("never runs")
class Never(unittest.TestCase):
    def test_nothing(self):
        pass


reveal_type(Never)
