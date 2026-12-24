# A builtin function given a value it refuses raises (Library Reference, "Built-in Functions"):
# `ValueError` for one of the right type that will not do, such as text that is no number (2.6.1 says
# what one is), and `TypeError` for one of the wrong type.
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker with it.

# --- Text that is a number is read.
reveal_type(int(" 12\n"))  # expect: Literal[12]
reveal_type(int("1_000"))  # expect: Literal[1000]
reveal_type(int("ff", 16))  # expect: Literal[255]
reveal_type(int("0x1F", 0))  # expect: Literal[31]
reveal_type(float(" 1.5e1 "))  # expect: Literal[15.0]
reveal_type(float("-.5"))  # expect: Literal[-0.5]
reveal_type(float("nan"))  # expect: float


# --- Text that is none is not.
def as_integer(text, base=10):
    try:
        return int(text, base)
    except ValueError:
        return "refused"


def as_float(text):
    try:
        return float(text)
    except ValueError:
        return "refused"


reveal_type(as_integer("1.5"))  # expect: Literal["refused"]
reveal_type(as_integer(""))  # expect: Literal["refused"]
reveal_type(as_integer("1__0"))  # expect: Literal["refused"]
reveal_type(as_integer("zz", 16))  # expect: Literal["refused"]
reveal_type(as_integer("5", 1))  # expect: Literal["refused"]
reveal_type(as_integer("012", 0))  # expect: Literal["refused"]
reveal_type(as_float("1,5"))  # expect: Literal["refused"]
reveal_type(as_float("e5"))  # expect: Literal["refused"]


# --- Values other builtins refuse.
outcome = "went on"
try:
    range(0, 5, 0)
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    chr(-1)
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    "a b".split("")
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    "a b".partition("")
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    dict([("a", 1), ("b",)])
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    open("x", "rw")
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    pow(2, 3, 0)
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    "%y" % 1
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    "100%" % ()
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    "{:d}".format("a")
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    "{".format(1)
except ValueError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]

# --- And types.
outcome = "went on"
try:
    range(10 / 2)
except TypeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    int([1])
except TypeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    ord("ab")
except TypeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    abs("a")
except TypeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    sum(["a"])
except TypeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    dict([1])
except TypeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
