# A method runs on an object that was made, and `self.x` is looked up in that object, its class and
# the classes that one inherits from (3.3.2). That some other class of the family is left for a
# subclass to finish (`raise NotImplementedError`), or is a mixin, says nothing of an object whose
# own class is complete.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. Python also
# has to raise wherever the checker reports an error.


def outcome(call):
    try:
        return call()
    except AttributeError:
        return "raised"


class Database:
    def __init__(self):
        self.state = "closed"

    def open(self):
        raise NotImplementedError

    def close(self):
        return self.stat


class Sqlite(Database):
    def open(self):
        return "open"


class DescribedMixin:
    def describe(self):
        return self.titel

    def name(self):
        return self.title


class Page(DescribedMixin):
    def __init__(self):
        self.title = "page"


# Nothing here is complete: what finishes it may well set `rows`.
class Reader:
    def read(self):
        raise NotImplementedError

    def count(self):
        return len(self.rows)


# Set by the class that finishes it.
class Shape:
    def area(self):
        raise NotImplementedError

    def half(self):
        return self.size / 2


class Square(Shape):
    def __init__(self):
        self.size = 4

    def area(self):
        return self.size * self.size


# Replaced in the only class that is complete: nothing made runs the first one.
class Plan:
    def run(self):
        raise NotImplementedError

    def cost(self):
        return self.price


class Free(Plan):
    def run(self):
        return "ran"

    def cost(self):
        return 0


closed = outcome(Sqlite().close)
reveal_type(closed)  # expect: Literal["raised"]

described = outcome(Page().describe)
reveal_type(described)  # expect: Literal["raised"]

name = outcome(Page().name)
reveal_type(name)  # expect: Literal["page"]

half = outcome(Square().half)
reveal_type(half)  # expect: float

cost = outcome(Free().cost)
reveal_type(cost)  # expect: Literal[0]
