# `collections.OrderedDict` and `collections.defaultdict` (Library Reference, `collections`):
# subclasses of `dict`. They hold items as a dict does, and `OrderedDict(...)` takes what
# `dict(...)` takes; but their class is their own, which `type()`, `__class__` and `isinstance`
# give, and each has what its class adds: `default_factory`, `move_to_end`. Two
# `OrderedDict`s are equal only with their items in the same order; with a plain dict, the
# order does not matter.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import collections
from collections import OrderedDict


class Field(object):
    def __init__(self, label):
        self.label = label


field = Field("name")

# --- Made as `dict(...)` makes a dict, and what it is given is left as it was.

empty = OrderedDict()
reveal_type(len(empty))  # expect: Literal[0]
pairs = OrderedDict([("name", field), ("size", 3)])
reveal_type(pairs["name"].label)  # expect: Literal["name"]
reveal_type(pairs["size"])  # expect: Literal[3]
reveal_type(field.label)  # expect: Literal["name"]
reveal_type(OrderedDict({"a": 1})["a"])  # expect: Literal[1]
reveal_type(OrderedDict(b=2)["b"])  # expect: Literal[2]
reveal_type(list(pairs))  # expect: list[Literal["name"] | Literal["size"]]

# --- Its class is its own.

reveal_type(type(pairs) is dict)  # expect: Literal[False]
reveal_type(type(pairs) is OrderedDict)  # expect: Literal[True]
reveal_type(pairs.__class__ is OrderedDict)  # expect: Literal[True]
reveal_type(isinstance(pairs, OrderedDict))  # expect: Literal[True]
reveal_type(isinstance(pairs, dict))  # expect: Literal[True]
reveal_type(isinstance({}, OrderedDict))  # expect: Literal[False]

counts = collections.defaultdict(int)
reveal_type(type(counts) is dict)  # expect: Literal[False]
reveal_type(type(counts) is collections.defaultdict)  # expect: Literal[True]
reveal_type(isinstance(counts, collections.defaultdict))  # expect: Literal[True]
reveal_type(isinstance(counts, dict))  # expect: Literal[True]
reveal_type(counts.default_factory is int)  # expect: Literal[True]
reveal_type(counts["missing"])  # expect: Literal[0]

# --- Equality: in order between two `OrderedDict`s, not with a plain dict.

forward = OrderedDict([("a", 1), ("b", 2)])
backward = OrderedDict([("b", 2), ("a", 1)])
reveal_type(forward == backward)  # expect: Literal[False]
reveal_type(forward == OrderedDict([("a", 1), ("b", 2)]))  # expect: Literal[True]
reveal_type(forward == {"b": 2, "a": 1})  # expect: Literal[True]

# --- `move_to_end` changes the order, which is not followed here.

moved = OrderedDict([("a", 1), ("b", 2)])
moved.move_to_end("a")
reveal_type(list(moved))  # expect: list[Literal["b"] | Literal["a"]]
reveal_type(moved == forward)  # expect: Literal[False]

# --- A `defaultdict`'s factory is any callable, called with nothing for a key it does not hold.


class Model:
    pass


def made_list():
    return ["made"]


registry = collections.defaultdict(OrderedDict)
registry["app"]["model"] = Model
reveal_type(registry["app"].get("model"))  # expect: type[Model]
reveal_type(type(registry["other"]) is OrderedDict)  # expect: Literal[True]
nested = collections.defaultdict(collections.defaultdict)
reveal_type(type(nested["a"]) is collections.defaultdict)  # expect: Literal[True]
by_function = collections.defaultdict(made_list)
reveal_type(by_function["k"])  # expect: list[Literal["made"]]
by_lambda = collections.defaultdict(lambda: 0)
reveal_type(by_lambda["k"])  # expect: Literal[0]
plain = collections.defaultdict(None)
reveal_type("k" in plain)  # expect: Literal[False]
