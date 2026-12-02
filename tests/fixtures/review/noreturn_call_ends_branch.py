# A call that never returns ends its branch: `sys.exit`, `exit()`, a helper that always
# raises, `assert False`.
import sys


def fail(msg):
    raise ValueError(msg)


def pick_exit(kind):
    if kind == 1:
        name = "one"
    else:
        sys.exit("unknown kind")
    return name


def pick_helper(kind):
    if kind == 1:
        name = "one"
    else:
        fail("unknown kind")
    return name


def pick_assert(kind):
    if kind == 1:
        name = "one"
    else:
        assert False, "unknown kind"
    return name


def pick_quit(kind):
    if kind == 1:
        name = "one"
    else:
        exit(2)
    return name


try:
    pick_helper(2)
except ValueError:
    print("caught ValueError")
try:
    pick_assert(2)
except AssertionError:
    print("caught AssertionError")
try:
    pick_quit(2)
except SystemExit:
    print("caught SystemExit")
pick_exit(2)
