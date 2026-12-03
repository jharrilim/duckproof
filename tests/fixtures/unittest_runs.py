# Once a module is imported, unittest makes an object of each class in it built on
# `unittest.TestCase` for each of its test methods, runs `setUp` on it, then the method. The
# checker does the same once the module has run, so what a test hands the code it tests is
# followed. Before, `self` in a test method was not known, and nothing reached through it (a
# helper such as `assertSQL`, what `setUp` set) was followed with what the test gave it.
import unittest
from functools import wraps


class Query(object):
    def __init__(self, table):
        self.table = table

    def where(self, cond):
        return Query(self.table + cond)

    def sql(self):
        return self.table.upper()


def render(query):
    return query.sql()


class Base(unittest.TestCase):
    def setUp(self):
        self.prefix = "t"

    def assertSQL(self, query, sql):
        self.assertEqual(render(query), sql)


class TestQuery(Base):
    def test_where(self):                 # error: this test fails
        self.assertSQL(Query(self.prefix).where(1), "T1")

    def test_fine(self):
        self.assertSQL(Query(self.prefix).where("a"), "TA")

    def test_raises(self):
        # unittest's own context manager, which may catch what is raised.
        with self.assertRaises(TypeError):
            Query(self.prefix).where(1)

    def helper(self):                     # not a test: unittest does not run it
        Query(self.prefix).where(1)

    @unittest.skip("not yet")
    def test_skipped(self):               # skipped: not run
        Query(self.prefix).where(2)


# A test inherits `test_where`, failing the same way: reported once, where it is written.
class TestAgain(TestQuery):
    pass


def requires(*models):
    def decorator(method):
        @wraps(method)
        def inner(self):
            method(self)
        return inner
    return decorator


# A decorated test runs through what the decorator made, and is reported at its `def`.
class TestDecorated(Base):
    @requires(Query)
    def test_render(self):                # error: this test fails
        render(Query(self.prefix).where(3))


# Not built on `unittest.TestCase`: nothing runs its methods, and `self` is not known.
class NotATest(object):
    def test_where(self):
        Query("t").where(self)
