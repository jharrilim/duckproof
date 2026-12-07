# `a < b < c` is `a < b and b < c`, with `b` evaluated once: each comparison is made and
# checked as one written alone, and the chain gives what `and` of them gives. Before, the
# operands were evaluated and what the chain gave was not known.
import os

n = int(os.environ.get("N", "3"))
reveal_type(0 < n < 10)
reveal_type(1 < 2 < 3)
reveal_type(1 < 3 < 2)
reveal_type(1 == 1 != 2)
reveal_type("a" in "abc" not in ("x",))

calls = []


def middle():
    calls.append(1)
    return 5


reveal_type(0 < middle() < 10)
reveal_type(len(calls))
