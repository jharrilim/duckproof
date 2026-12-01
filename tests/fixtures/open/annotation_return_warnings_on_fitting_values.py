# `type::annotation` warnings on functions whose returned value always fits what is declared.
import sys


def read_port(text) -> int:           # pycheck: warning[type::annotation] `read_port` returns `Literal[1] | None`, but is declared to return `int`
    while True:                       # Python: the loop only ends by `return`; the function never returns None
        if text:
            return 1
        text = "80"


def wait_for_value() -> int:          # pycheck: warning[type::annotation] `wait_for_value` returns `None | int` ...
    value = None
    while value is None:              # Python: after the loop `value` is not None
        value = len(sys.argv)
    return value


def fail(message):
    raise RuntimeError(message)


def not_supported() -> int:           # pycheck: warning[type::annotation] `not_supported` returns `None` ...
    fail("not supported")             # Python: never returns at all


def sign(negative) -> int:            # pycheck: warning[type::annotation] `sign` returns `int | None` ...
    result = None
    if negative:
        result = -1
    if not negative:                  # Python: one of the two always runs
        result = 1
    return result


def only_ints(mixed) -> "list[int]":  # pycheck: warning[type::annotation] `only_ints` returns `list[Literal[1] | Literal["s"]]` ...
    values = [1, "s"]
    return [v for v in values if isinstance(v, int)]      # Python: [1]


print(read_port(""), wait_for_value(), sign(True), sign(False), only_ints(None))
