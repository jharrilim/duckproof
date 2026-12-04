# `assert test, msg` is `if not test: raise AssertionError(msg)`: code after it sees the test
# hold, as Python runs it without `-O`. Before, it was not modelled: every name it read became
# `Unknown`.

import os

def pick(flag):
    found = None
    if flag:
        found = "x"
    assert found is not None, "nothing found"
    reveal_type(found)  # Literal["x"]
    return found


pick(True)


class Node(object):
    def __init__(self, name):
        self.name = name


def make(flag):
    return Node("n") if flag else None


made = make(os.environ.get("DUCKPROOF_UNSET") is None)
assert made is not None
reveal_type(made)  # Node
reveal_type(made.name)  # Literal["n"]

# What the test reads is still known afterwards, and so is what its call requires.
limit = 3
assert limit > 0
reveal_type(limit)  # Literal[3]


def count(items):
    assert len(items) < 10
    return len(items)


count([1, 2])
count(None)  # error: `None` has no length

# The message is evaluated only when the test fails, and that is when it fails.
assert limit, "limit" + 1
