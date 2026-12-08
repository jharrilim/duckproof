# A renderer that walks a tree of nodes with one method, as peewee's `Context.sql` does. A
# mistake in a render is found only if every step on the way there is followed: which branch
# `isinstance` takes on a node read from a tuple by a loop's index, which keywords
# `**overrides` holds, and the state popped off the stack when a `with` block ends. Before,
# each of those lost the render. (peewee's own `UPDATE ... FROM` needs some 1,700 calls, more
# than one call is given; see the docs' contributing/history/render.md.)
import inspect

from unseen import anything


class Node(object):
    pass


class State(object):
    def __init__(self, scope=0, parens=False, **settings):
        self.scope = scope
        self.parens = parens
        self.settings = settings


class Context(object):
    def __init__(self):
        self.state = State()
        self.stack = []
        self.parts = []

    def __call__(self, **overrides):
        if overrides.get("scope") == self.state.scope:
            del overrides["scope"]
        self.stack.append(self.state)
        self.state = State(**overrides)
        return self

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.state = self.stack.pop()

    def sql(self, obj):
        if isinstance(obj, (Node, Context)):
            return obj.__sql__(self)
        elif inspect.isclass(obj):
            return self.literal(obj.__name__)
        return self.value(obj)

    def literal(self, text):
        self.parts.append(text)
        return self

    def value(self, value):
        converter = self.state.settings.get("converter")
        if converter:
            value = converter(value)
        self.parts.append("?")
        return self


class SQL(Node):
    def __init__(self, text):
        self.text = text

    def __sql__(self, ctx):
        return ctx.literal(self.text)


# The node at `self.nodes[i]` is one of the tuple's: each is a `Node`, so `sql` takes its first
# branch for all of them, and only that one.
class NodeList(Node):
    def __init__(self, nodes, glue=" "):
        self.nodes = nodes
        self.glue = glue

    def __sql__(self, ctx):
        with ctx(scope=1, parens=True):
            for i in range(len(self.nodes) - 1):
                ctx.sql(self.nodes[i])
                ctx.literal(self.glue)
            ctx.sql(self.nodes[len(self.nodes) - 1])
        return ctx


class Subquery(Node):
    def __sql__(self, ctx):
        with ctx.scope_subquery():
            return ctx.literal("(...)")


ctx = Context()
reveal_type(ctx.sql(NodeList((SQL("a"), SQL("b")))))
reveal_type(ctx.state)
ctx.sql(NodeList((SQL("x"), Subquery())))  # error: `Context` has no attribute `scope_subquery`


# `**kwargs` holds the keywords it was given, under their names; one it was not given is not
# there.
def options(**kwargs):
    return kwargs


given = options(scope=1, parens=True)
reveal_type(given)
reveal_type(given.get("converter"))


# A value made of what it is given, for each item of a value not known: each `Value(item)` is
# handed just what the one making it was, and is not followed further.
class Value(Node):
    def __init__(self, value):
        self.value = value
        if isinstance(value, (list, tuple)):
            self.values = [Value(item) for item in value]


reveal_type(Value(anything))
