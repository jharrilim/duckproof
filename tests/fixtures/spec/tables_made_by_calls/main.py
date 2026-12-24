# A dict changes only through an operation applied to it (Built-in Types, "Mapping Types"), however it
# was made: by a display, by `dict(...)`, or by calling a class built on `dict` whose methods only read.
# `__all__` (7.11) says which names a star import takes and changes nothing, and a function that only
# reads from its parameter changes nothing it is passed. Reading an attribute such an object does not have
# calls `__getattr__` of its class (3.3.2), which another file may change, as it may the table.
import tables
from tables import KEPT, OPS

__all__ = ["LISTED", "reads"]
LISTED = {"x": 1}
MADE = dict(x=1, y="b")
PASSED = {"x": 1}
ITEMS = list((1, 2))


class Attrs(dict):
    def __getattr__(self, name):
        try:
            return self[name]
        except KeyError:
            raise AttributeError(name)


class Filling(dict):
    def __getattr__(self, name):
        return self.setdefault(name, 0)


TABLE = Attrs(AND="and", OR="or")
FILLING = Filling(x=1)


def copied(source, more):
    merged = source.copy()
    merged.update(more)
    return merged


def reads():
    reveal_type(LISTED["x"])  # expect: Literal[1]
    reveal_type("y" in LISTED)  # expect: Literal[False]
    reveal_type(MADE["y"])  # expect: Literal["b"]
    reveal_type(MADE.get("z"))  # expect: None
    reveal_type(PASSED["x"])  # expect: Literal[1]
    reveal_type("b" in PASSED)  # expect: Literal[False]
    reveal_type(ITEMS[0])  # expect: Literal[1]
    reveal_type(TABLE["AND"])  # expect: Literal["and"]
    reveal_type(TABLE.OR)  # expect: Literal["or"]
    reveal_type(hasattr(TABLE, "XOR"))  # expect: Literal[False]
    reveal_type(getattr(TABLE, "XOR", None))  # expect: None


def filling():
    reveal_type("y" in FILLING)  # expect: bool


def missing():
    try:
        TABLE.XOR
        outcome = "went on"
    except AttributeError:
        outcome = "caught"
    reveal_type(outcome)  # expect: Literal["caught"]
    try:
        TABLE["XOR"]
        outcome = "went on"
    except KeyError:
        outcome = "caught"
    reveal_type(outcome)  # expect: Literal["caught"]


copied(PASSED, {"b": 2})
reads()
missing()
FILLING.y
filling()
reveal_type(OPS.EQ)  # expect: Literal["="]
reveal_type(KEPT["a"])  # expect: Literal[1]
tables.FILLED["LT"] = "<"
reveal_type(tables.filled())  # expect: Literal["<"]
tables.Given.shown = 3
reveal_type(tables.given())  # expect: Literal[3]
