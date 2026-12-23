# A function body reads a module-level name when it runs (4.2.2). A name bound by one statement
# that runs once, never deleted, that no function binds again (`global`) and no other code sets
# from outside (`module.NAME = ...`, or by a string naming it), holds then what that statement
# gave it; bound to a value no operation changes (a number, a string, `None`, a tuple of such),
# the body, checked on its own, knows it. A name bound in a loop, bound again, deleted or set
# from outside may hold anything by then.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import config

SIZE = 3
LABEL = "size"
PAIR = ("a", 1)
NOTHING = None
CHOSEN = 1 if config.NAME == "config" else 2


def sizes():
    reveal_type(SIZE)  # expect: Literal[3]
    reveal_type(SIZE * 2)  # expect: Literal[6]
    reveal_type(LABEL.upper())  # expect: Literal["SIZE"]
    reveal_type(PAIR[1])  # expect: Literal[1]
    reveal_type(NOTHING)  # expect: None
    reveal_type(CHOSEN)  # expect: Literal[1]
    return SIZE


# Bound again by a function.
COUNT = 0


def bump():
    global COUNT
    COUNT = COUNT + 1


def count():
    return COUNT


# Bound in a loop: the body may run after any pass.
for STEP in (1, 2):
    pass


def step():
    return STEP


# Set from outside, as an attribute of the module.
def level():
    return config.LEVEL


def raise_level():
    config.LEVEL = 4


# Deleted after a function reading it is defined.
GONE = 1


def gone():
    try:
        return GONE
    except NameError:
        return "deleted"


del GONE

reveal_type(sizes())  # expect: Literal[3]
bump()
reveal_type(count())  # expect: Literal[1]
reveal_type(step())  # expect: Literal[2]
raise_level()
reveal_type(level())  # expect: Literal[4]
reveal_type(gone())  # expect: Literal["deleted"]
