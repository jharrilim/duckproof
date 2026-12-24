# `callable(x)` (Library Reference, "Built-in Functions") is true for a function, a class and an
# object whose class defines `__call__` (3.3.6), and false for any other. Where it is asked of one
# of several things, the way it goes tells which of them it is, and so does `hasattr`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import sys

some = len(sys.argv) > 5


def given():
    return "given"


class Called(object):
    def __call__(self):
        return "called"


class Plain(object):
    pass


def pick(one, other):
    return one if some else other


def run(value):
    return value() if callable(value) else value


reveal_type(run(0))  # expect: Literal[0]
reveal_type(run(given))  # expect: Literal["given"]
reveal_type(run(Called()))  # expect: Literal["called"]
reveal_type(run(Plain()))  # expect: Plain

# --- One of several, none of which can be called: the test is false whichever it is.
reveal_type(callable(pick(0, object())))  # expect: Literal[False]
reveal_type(callable(pick(None, Plain())))  # expect: Literal[False]
reveal_type(run(pick(0, "x")))  # expect: Literal[0] | Literal["x"]
nothing = pick("x", object())
reveal_type("went" if callable(nothing) else "not")  # expect: Literal["not"]

# --- All of which can.
reveal_type(callable(pick(given, Called)))  # expect: Literal[True]

# --- Some of which can.
reveal_type(run(pick(0, given)))  # expect: Literal["given"] | Literal[0]
reveal_type(run(pick(Plain(), Called())))  # expect: Literal["called"] | Plain


# --- Asked of what an attribute holds.
class Holder(object):
    def __init__(self, default):
        self.default = default

    def get(self):
        if callable(self.default):
            return self.default()
        return self.default

    def text(self):
        if hasattr(self.default, "upper"):
            return self.default.upper()
        return "none"


reveal_type(Holder(0).get())  # expect: Literal[0]
reveal_type(Holder(pick(0, given)).get())  # expect: Literal["given"] | Literal[0]
reveal_type(Holder(pick("a", 1)).get())  # expect: Literal["a"] | Literal[1]
reveal_type(Holder(pick("a", 1)).text())  # expect: Literal["A"] | Literal["none"]

# --- What `object()` gives is an object of `object` alone: an instance of no other class (3.2).
nothing = object()
reveal_type(isinstance(nothing, Plain))  # expect: Literal[False]
reveal_type(isinstance(nothing, (int, str)))  # expect: Literal[False]
reveal_type(isinstance(nothing, object))  # expect: Literal[True]
either = pick(object(), Plain())
if isinstance(either, Plain):
    reveal_type(either)  # expect: Plain
