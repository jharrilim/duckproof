# A `with` whose manager is not one object of a single project class is taken to let
# exceptions through (infer/flow.rs `infer_with`: `manager.instance_class()` is `None` for a
# union or a parameter, so it goes the "outside the project" way, and `named_for_catching`
# knows only six names). What the body raises is then reported, though the manager catches it.
# (The known-limits list in the coverage docs mentions the `contextmanager` case, with no repro.)
#
# was: error[type::missing-attribute] at lines 35, 41 and 57;
#          error[type::failing-call] at line 77 ("this call fails: `Article` is missing
#          required argument(s): `title`", raised at line 69).
# Python:  every statement runs without raising.
import sys
import unittest
from contextlib import contextmanager


class Strict:
    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return None


class Lenient:
    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return True                       # swallows what the body raises


# A union of project managers, one of which swallows.
manager = Lenient() if len(sys.argv) < 50 else Strict()
with manager:
    None.close()                          # error (Python: swallowed by Lenient)


# A manager passed in.
def guarded(manager):
    with manager:
        return None.value                 # error, at the definition


guarded(Lenient())                        # Python: returns None


# A contextmanager-decorated function that catches (named neither `suppress` nor `raises`).
@contextmanager
def ignored(*exceptions):
    try:
        yield
    except exceptions:
        pass


with ignored(AttributeError):
    None.close()                          # error (Python: caught)


# Django's `SimpleTestCase.assertRaisesMessage`, a wrapper around `assertRaisesRegex`.
class SimpleTestCase(unittest.TestCase):
    def assertRaisesMessage(self, expected_exception, expected_message):
        return self.assertRaisesRegex(expected_exception, expected_message)


class ArticleTests(SimpleTestCase):
    def test_requires_title(self):
        with self.assertRaisesMessage(TypeError, "required positional argument"):
            Article()                     # missing `title` is what the test checks


class Article:
    def __init__(self, title):
        self.title = title


ArticleTests("test_requires_title").test_requires_title()   # error: failing-call (Python: passes)
