# A call made again in a test, from the same state, is taken from what it did the first time.
# A `defaultdict` it made is made again under a name of its own, and keeps its factory: reading
# a key it does not hold calls the factory, as before. Before, the second dict was taken for a
# plain one, and the test was said to fail with a key it does not hold.
import unittest
from collections import defaultdict


def make():
    return defaultdict(list)


class TestDefaults(unittest.TestCase):
    def test_twice(self):
        first = make()
        second = make()
        first["a"].append(1)
        second["b"].append(2)
