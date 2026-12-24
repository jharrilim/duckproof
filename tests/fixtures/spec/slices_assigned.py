# Assigning to a slicing (7.2) asks the object with `__setitem__`, handed the `slice` that
# `start:stop:step` makes (6.3.3). A list goes through the value and puts what it gives in the place
# of what the slice picks (Library Reference, "Mutable Sequence Types"): as many as there are, or
# with a step, exactly as many as it picks.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import json

held = [1, 2, 3, 4]
held[1:3] = ["a"]
reveal_type(len(held))  # expect: Literal[3]
reveal_type(held[1])  # expect: Literal["a"]
reveal_type(held[2])  # expect: Literal[4]

# --- In place: every name for the list sees it.
other = held
held[:] = ["x", "y"]
reveal_type(other)  # expect: list[Literal["x"] | Literal["y"]]
held[:] = []
reveal_type(len(other))  # expect: Literal[0]

# --- Put in between, before and after.
held = [1, 2]
held[1:1] = (7, 8)
reveal_type(held[1])  # expect: Literal[7]
reveal_type(held[3])  # expect: Literal[2]
held[:0] = [0]
reveal_type(held[0])  # expect: Literal[0]
held[len(held) :] = ["last"]
reveal_type(held[-1])  # expect: Literal["last"]
held[2:1] = ["in"]
reveal_type(held[2])  # expect: Literal["in"]

# --- With a step, one for each.
held = [1, 2, 3, 4]
held[::2] = ["a", "b"]
reveal_type(held[2])  # expect: Literal["b"]
reveal_type(held[3])  # expect: Literal[4]
held[::-1] = range(4)
reveal_type(held[0])  # expect: Literal[3]

# --- Whatever can be gone through.
held = [0, 0]
held[0:1] = "ab"
reveal_type(held[1])  # expect: Literal["b"]
held[:] = {"k": 1}
reveal_type(held)  # expect: list[Literal["k"]]
held[:] = (one.upper() for one in ["g", "h"])
reveal_type(held[0].lower())  # expect: str
held = [1, 2]
held[1:] = held
reveal_type(len(held))  # expect: Literal[3]
given = ["v"]
held[:] = given
reveal_type(given)  # expect: list[Literal["v"]]
given.append(1)
reveal_type(len(held))  # expect: Literal[1]


# --- The objects themselves are put in.
class Box(object):
    def __init__(self):
        self.n = 1


box = Box()
boxes = [None]
boxes[:] = [box]
boxes[0].n = "changed"
reveal_type(box.n)  # expect: Literal["changed"]


# --- From inside a function, and held by an object.
def empty(items):
    items[:] = []


full = [1, 2]
empty(full)
reveal_type(len(full))  # expect: Literal[0]


class Holder(object):
    def __init__(self):
        self.items = [1, 2]

    def keep(self, items):
        self.items[:] = items


holder = Holder()
holder.keep(["n"])
reveal_type(holder.items)  # expect: list[Literal["n"]]


# --- Bounds not known, and in what several names are assigned.
held = ["a", "b"]
held[json.loads("1") :] = ["z"]
reveal_type(held[0].upper())  # expect: str
held = [1, 2, 3]
held[0:2], last = ["p"], 5
reveal_type(held[0])  # expect: Literal["p"]
first = held[1:] = ["q"]
reveal_type(held[1])  # expect: Literal["q"]

# --- `+=` reads the slice, adds, and puts it back, its bounds evaluated once.
calls = []


def start():
    calls.append(1)
    return 1


held = [1, 2, 3]
held[start() : 2] += ["w"]
reveal_type(held[2])  # expect: Literal["w"]
reveal_type(held[3])  # expect: Literal[3]
reveal_type(len(calls))  # expect: Literal[1]


# --- An object of the program's is handed the `slice`, or a tuple with one in it.
class Kept(object):
    def __setitem__(self, part, value):
        self.put = part


kept = Kept()
kept[1:2] = "v"
reveal_type(kept.put.start)  # expect: Literal[1]
reveal_type(kept.put.step)  # expect: None
kept[:3, "x"] = "v"
reveal_type(kept.put[0].stop)  # expect: Literal[3]
reveal_type(kept.put[1])  # expect: Literal["x"]


# --- What `+=` leaves is assigned to an object's item too (7.2.1), changed in place or not.
class Row(object):
    def __init__(self):
        self.cells = [1]
        self.puts = 0

    def __getitem__(self, at):
        return self.cells

    def __setitem__(self, at, value):
        self.puts += 1


row = Row()
row[0] += [2]
reveal_type(row.puts)  # expect: Literal[1]
reveal_type(len(row.cells))  # expect: Literal[2]
