# A call made again in a test, from the same state, is taken from what it did the first time,
# but only where following it again would do the same. Each test here once came out otherwise
# taken from memory than followed.
import os
import unittest
from collections import defaultdict


# A call that makes a class makes a new one each time: two calls, two classes, two keys.
def make_class():
    class Made:
        pass

    return Made


class TestClassesMade(unittest.TestCase):
    def test_two_classes(self):
        first = make_class()
        second = make_class()
        held = {first: 1, second: "s"}
        reveal_type(held[first])
        held[first] + 1


# The factory of a `defaultdict` made again is the method of the object made with it, not of
# the one made the first time.
class Counter:
    def __init__(self):
        self.value = 1

    def new(self):
        return self.value


def make_counted():
    counter = Counter()
    return counter, defaultdict(counter.new)


class TestFactoryMadeAgain(unittest.TestCase):
    def setUp(self):
        self.make = make_counted

    def test_factory_of_its_own(self):
        first, _ = self.make()
        _, counted = self.make()
        first.value = "s"
        counted["k"] + 1


# A function whose defaults were changed since does something else.
def given(value="s"):
    return value


def give():
    return given()


class TestDefaultsChanged(unittest.TestCase):
    def test_after_change(self):
        give()
        given.__defaults__ = (1,)
        reveal_type(give())
        give() + 1


# What is wrong in a call is reported only where the call is certain to be reached: the same
# call made first under a test of unknown outcome, then on every path, fails the second time.
def lookup(held):
    return held["missing"]


class TestReachedOnEveryPath(unittest.TestCase):
    def setUp(self):
        self.held = {"a": 1}

    def test_second_time_certain(self):
        if os.environ.get("DUCKPROOF_FIXTURE_UNSET"):
            lookup(self.held)
        lookup(self.held)


# A `__getattr__` that always raises `AttributeError` says the attribute is missing, the second
# time it is called as the first.
class NoAttributes:
    def __getattr__(self, name):
        raise AttributeError(name)


def read_first(held):
    return held.missing


def read_second(held):
    return held.missing


class TestHookRaises(unittest.TestCase):
    def setUp(self):
        self.held = NoAttributes()

    def test_missing_twice(self):
        if os.environ.get("DUCKPROOF_FIXTURE_UNSET"):
            read_first(self.held)
        read_second(self.held)


# A loop that does not settle gives up on everything there is, each time it runs: a list made
# before the call is not known after it.
def churn():
    nested = 0
    while os.environ.get("DUCKPROOF_FIXTURE_UNSET"):
        nested = (nested,)
    return 1


class TestGivesUpEachTime(unittest.TestCase):
    def test_not_known_after(self):
        churn()
        churn()
        items = [1]
        churn()
        reveal_type(items)


# A call of a function that is running, with what it was given, is cut short: a call remembered
# while it was not is not taken while it is.
class Mode:
    pass


mode = Mode()
mode.name = "x"


def outer():
    if mode.name == "outer":
        mode.name = "inner"
        return through()
    return 1


def through():
    found = outer()
    nothing()
    return found


def nothing():
    return None


def start():
    return through()


class TestCutWhileRunning(unittest.TestCase):
    def test_inside_itself(self):
        mode.name = "inner"
        start()
        mode.name = "outer"
        reveal_type(outer())
