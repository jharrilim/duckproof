# A call that unpacks a value the checker holds: `f(*items)` with a tuple of known length, or
# `f(**options)` with a dict whose key is a known string. Before, either was a call of code
# that is not followed: what it was handed was forgotten, and so was peewee's `Context`, which
# hands `self.state(**overrides)` the keywords it was given.
import sys


class State(object):
    def __init__(self, scope=1, settings=None):
        self.scope = scope
        self.settings = settings

    def __call__(self, scope=None, **kwargs):
        scope = self.scope if scope is None else scope
        return State(scope, kwargs)


class Context(object):
    def __init__(self):
        self.stack = []
        self.state = State()

    def __call__(self, **overrides):
        if overrides.get("scope") == self.state.scope:
            del overrides["scope"]
        self.stack.append(self.state)
        self.state = self.state(**overrides)
        return self

    def __enter__(self):
        return self

    # Called with three values, which go to `*exc`.
    def __exit__(self, *exc):
        self.state = self.stack.pop()


ctx = Context()
reveal_type(ctx(scope=2))
reveal_type(ctx.state)
with ctx(scope=3):
    reveal_type(ctx.stack)
reveal_type(ctx)


# A key of the dict may or may not be there: a parameter with a default is either. One that
# is certainly not there is missing.
def needs(a, b=1):
    return (a, b)


maybe = {"a": "x"} if len(sys.argv) else {}
reveal_type(needs(**maybe))
given = {"b": "y"}
reveal_type(needs("z", **given))
needs(**given)                            # error: `needs` is missing required argument(s): `a`


# The items of a tuple are passed in order, read from an attribute the object holds.
class Entity(object):
    def __init__(self, *path):
        self.path = path


class Table(object):
    def __init__(self, name):
        self.path = (name,)

    def entity(self):
        return Entity(*self.path)


reveal_type(Table("users").entity().path)


# A method `None` does not have: where the object is `None`, the call raises, and where it
# goes on, it is the rest.
data = {"k": 1} if len(sys.argv) else None
reveal_type(data.items())


# Objects made on each pass of a loop: a new one is not one of those made before it, so
# setting what it holds leaves them, and what they hold, as they were.
class Pair(object):
    def __init__(self, left, right):
        self.left = left
        self.right = right


class Key(object):
    pass


items = [(Key(), 1)]
pairs = []
for key, value in items:
    pairs.append(Pair(key, Pair(value, value)))
reveal_type(items)
reveal_type(pairs)
