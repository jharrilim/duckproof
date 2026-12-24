# Assignment to a target list (7.2): the value is gone through and must give as many items as there
# are targets, or, with a starred one, at least as many as the others; `ValueError` is raised
# otherwise. The starred target is assigned a list of what is left over.
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker with it.

# --- What each kind of value gives.
a, b = "xy"
reveal_type(b)  # expect: Literal["y"]
a, b = {"k": 1, "j": 2}
reveal_type(a)  # expect: Literal["k"] | Literal["j"]
a, b = "host:80".split(":")
reveal_type(b)  # expect: Literal["80"]
(a, b), c = [(1, 2), 3]
reveal_type(b)  # expect: Literal[2]
[a, b] = range(2)
reveal_type(b)  # expect: Literal[1]

# --- A starred target takes what is left over, as a list.
first, *rest = [1, 2, 3]
reveal_type(first)  # expect: Literal[1]
reveal_type(rest)  # expect: list[int]
reveal_type(len(rest))  # expect: Literal[2]
*init, last = ("p", "q", "r")
reveal_type(last)  # expect: Literal["r"]
reveal_type(init[1])  # expect: Literal["q"]
head, *middle, tail = (1, 2)
reveal_type(len(middle))  # expect: Literal[0]
reveal_type(tail)  # expect: Literal[2]
(*every,) = "ab"
reveal_type(every)  # expect: list[str]
x, (y, *z) = 1, (2, 3, 4)
reveal_type(y)  # expect: Literal[2]
reveal_type(len(z))  # expect: Literal[2]


class Box(object):
    pass


box = Box()
box.head, *box.tail = [5, 6, 7]
reveal_type(box.head)  # expect: Literal[5]
reveal_type(len(box.tail))  # expect: Literal[2]

# The list is a new one.
source = [1, 2]
(*copy,) = source
copy.append(3)
reveal_type(len(source))  # expect: Literal[2]
reveal_type(len(copy))  # expect: Literal[3]

# --- In a loop and a comprehension.
for key, *values in [("k", 1, 2)]:
    reveal_type(key)  # expect: Literal["k"]
    reveal_type(len(values))  # expect: Literal[2]
reveal_type([len(more) for one, *more in [(1, 2, 3)]])  # expect: list[Literal[2]]


# --- The wrong number raises `ValueError`, and nothing is assigned.
def outcome(value):
    left = "unset"
    try:
        left, right = value
    except ValueError:
        return left
    return right


reveal_type(outcome((1, 2, 3)))  # expect: Literal["unset"]
reveal_type(outcome([1]))  # expect: Literal["unset"]
reveal_type(outcome("abc"))  # expect: Literal["unset"]
reveal_type(outcome({"a": 1}))  # expect: Literal["unset"]
reveal_type(outcome({"a", "b", "c"}))  # expect: Literal["unset"]
reveal_type(outcome({"a": 1, "b": 2, "c": 3}.items()))  # expect: Literal["unset"]
reveal_type(outcome(range(3)))  # expect: Literal["unset"]
reveal_type(outcome((1, "r")))  # expect: Literal["r"]


def starred(value):
    try:
        one, two, *more = value
    except ValueError:
        return "too few"
    else:
        return len(more)


reveal_type(starred((1,)))  # expect: Literal["too few"]
reveal_type(starred((1, 2)))  # expect: Literal[0]
reveal_type(starred([1, 2, 3]))  # expect: Literal[1]


def looped(pairs):
    seen = 0
    try:
        for one, two in pairs:
            seen += 1
    except ValueError:
        return seen
    return "all"


reveal_type(looped([(1, 2), (3, 4, 5)]))  # expect: Literal[1]
reveal_type(looped([(1, 2), (3, 4)]))  # expect: Literal["all"]


def handled_elsewhere():
    try:
        try:
            one, two = (1, 2, 3)
        except TypeError:
            return "TypeError"
    except ValueError:
        return "ValueError"


reveal_type(handled_elsewhere())  # expect: Literal["ValueError"]
