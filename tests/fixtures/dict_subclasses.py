# A class that inherits from `dict`, with no class of the project after `dict` in the order its
# attributes are found in, holds a dict: subscripting it, `len`, `in`, going through it and
# `dict`'s methods go to that dict, unless the project's classes define them. A key a dict
# certainly does not hold raises `KeyError`, which a handler for it catches, and an attribute
# whose `__getattr__` certainly raises `AttributeError` is missing. Before, such a class was
# opaque, as any class with a base from outside the project is; `dict(...)` with keywords was not
# followed; and a missing key gave what the dict's values may be. peewee's `OP = attrdict(...)`.
import sys

from unseen import register


class attrdict(dict):
    def __getattr__(self, attr):
        try:
            return self[attr]
        except KeyError:
            raise AttributeError(attr)


OP = attrdict(EQ="=", LIKE="LIKE")
reveal_type(OP["EQ"])
reveal_type(OP.EQ)
reveal_type(OP.get("NE"))
reveal_type(len(OP))
reveal_type("LIKE" in OP)
reveal_type(isinstance(OP, dict))
OP["NE"] = "!="
reveal_type(OP.NE)
OP.LIKE_x  # error
for key in OP:
    reveal_type(key)

plain = dict(a=1, b="two")
reveal_type(plain)
plain["c"]  # error


def lookup(name):
    try:
        return plain[name]
    except KeyError:
        return None


reveal_type(lookup("a"))
reveal_type(lookup("z"))


# With `dict` ahead of a class of the project, what `dict` defines is found first (3.3.3.4): its
# `keys`, as the stub declares it, not the mixin's.
class Mixin(object):
    def keys(self):
        return "mixin"


class Ordered(dict, Mixin):
    pass


reveal_type(Ordered(a=1).keys())


# A value that is a dict or `None`: putting an item in `None` raises, so where the path goes on it
# is the dict, which now holds the item. Before, the item was not put in at all.
maybe = {"model": 1} if len(sys.argv) else None
maybe["extra"] = 2
reveal_type(maybe["extra"])


# A function handed on, inside a call, to code that is not followed, may change what it reaches
# in the function it was made in, whenever that code runs it. Before, that was looked for in the
# call it was handed on in, and the dict below was still known to be empty.
def hand_on(hook):
    register(hook)


def counted():
    state = {}

    def hook():
        state["calls"] = 1

    hand_on(hook)
    reveal_type(state)
    return state


counted()
