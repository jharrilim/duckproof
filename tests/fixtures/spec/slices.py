# `x[a:b:c]` is `x[slice(a, b, c)]`, with `None` for a bound left out (6.3.3): what the object's
# `__getitem__` is handed. A `slice` holds its bounds as they were given, as `start`, `stop` and
# `step` (3.2.13.4), and picks the same items wherever it is used. Assigning to a slice of a list
# puts what the value holds where those items were (7.2).
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import sys

some = len(sys.argv) > 5


class Row(object):
    pass


class Bounds(object):
    def __getitem__(self, part):
        return part.start, part.stop, part.step


# --- What `__getitem__` is handed.
asked = Bounds()
reveal_type(asked[1:2])  # expect: tuple[Literal[1], Literal[2], None]
reveal_type(asked[:2])  # expect: tuple[None, Literal[2], None]
reveal_type(asked[::-1])  # expect: tuple[None, None, Literal[-1]]
reveal_type(asked[:])  # expect: tuple[None, None, None]
reveal_type(asked["a":"b"])  # expect: tuple[Literal["a"], Literal["b"], None]
reveal_type(asked[slice(3)])  # expect: tuple[None, Literal[3], None]
row = Row()
row.seen = 1
reveal_type(asked[row:])  # expect: tuple[Row, None, None]


# --- One that hands it on, and one that tells an index from a slice.
class Rows(object):
    def __init__(self, held):
        self.held = held

    def __getitem__(self, item):
        if isinstance(item, slice):
            if item.stop is None or item.stop < 0:
                return "all"
            return self.held[item]
        return self.held[item]


rows = Rows([Row(), Row(), Row()])
reveal_type(rows[0])  # expect: Row
reveal_type(len(rows[:2]))  # expect: Literal[2]
reveal_type(rows[:2][0])  # expect: Row
reveal_type(rows[1:])  # expect: Literal["all"]
reveal_type(rows[:-1])  # expect: Literal["all"]
reveal_type(Rows((1, "b", None))[:2])  # expect: tuple[Literal[1], Literal["b"]]
reveal_type(Rows("abc")[:2])  # expect: Literal["ab"]


def first(found):
    part = found[:1]
    if part:
        return part[0]


reveal_type(first(rows))  # expect: Row
reveal_type(first(Rows([])))  # expect: None

# --- A slice on its own.
part = slice(1, None)
reveal_type(part.start)  # expect: Literal[1]
reveal_type(part.stop)  # expect: None
reveal_type([1, 2, 3][part])  # expect: list[int]
reveal_type("abc"[part])  # expect: Literal["bc"]
reveal_type((1, 2, 3)[part])  # expect: tuple[Literal[2], Literal[3]]
reveal_type(isinstance(part, slice))  # expect: Literal[True]
reveal_type(isinstance(part, int))  # expect: Literal[False]
several = slice(1) if some else slice(1, 2)
reveal_type((1, "b")[several])  # expect: tuple[Literal["b"]] | tuple[Literal[1]]

# --- The positions it picks from so many items.
reveal_type(slice(None, None, -1).indices(3))  # expect: tuple[Literal[2], Literal[-1], Literal[-1]]
reveal_type(slice(-2, 10).indices(5))  # expect: tuple[Literal[3], Literal[5], Literal[1]]
reveal_type(slice(4, 1).indices(3))  # expect: tuple[Literal[3], Literal[1], Literal[1]]
reveal_type(slice(9, None, -2).indices(4))  # expect: tuple[Literal[3], Literal[-1], Literal[-2]]


class Every(object):
    def __getitem__(self, item):
        return [n for n in range(*item.indices(4))]


reveal_type(Every()[1:3])  # expect: list[int]

# --- Assigned to, and deleted.
held = [1, 2, 3]
held[slice(0, 2)] = ["a"]
reveal_type(held[0])  # expect: Literal["a"]
reveal_type(held[1])  # expect: Literal[3]
reveal_type(len(held))  # expect: Literal[2]
held = [1, 2, 3]
held[slice(2, 1)] = ("a", "b")
reveal_type(held[2])  # expect: Literal["a"]
reveal_type(held[-1])  # expect: Literal[3]
reveal_type(len(held))  # expect: Literal[5]


def put(held, part: slice):
    held[part] = ["a"]
    return held[0]


reveal_type(put([1, 2], slice(1)))  # expect: Literal["a"]


class Kept(object):
    def __setitem__(self, part, value):
        self.put = part.start, value

    def __delitem__(self, part):
        self.gone = part.start, part.stop


kept = Kept()
kept[slice(1, 2)] = "v"
reveal_type(kept.put)  # expect: tuple[Literal[1], Literal["v"]]
del kept[3:4]
reveal_type(kept.gone)  # expect: tuple[Literal[3], Literal[4]]
