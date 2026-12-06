# A test hands the class to unittest's own `assertIsInstance`, which is not followed. That
# happens when unittest runs the test, which the checker follows once this module is imported
# and then puts back as if it had not run: defining the test does not do it. Before, inferring
# the definition marked `Thing` as handed on for every file checked after this one.
import unittest

from things import Thing


class ThingTests(unittest.TestCase):
    def test_thing(self):
        self.assertIsInstance(Thing("a"), Thing)
