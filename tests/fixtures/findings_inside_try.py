# What is found inside a `try` is left out only where the handler would catch what Python
# raises there (8.4). A `reveal_type` raises nothing, and a call that fails raises what the
# function it calls does. Nor does an annotation that does not fit raise, but code ready for a
# `TypeError` in particular expects that: it is said only where the handler is for anything.
def double(n: int):
    return n


def name_of(thing, wanted):
    if wanted:
        return thing.name
    return 1


try:
    reveal_type(1)
    count: int = "one"
    double("two")
except TypeError:
    pass

try:
    reveal_type(2)
    double("two")
except Exception:
    pass

# `AttributeError`, which this handler does not catch.
try:
    name_of(None, True)
except TypeError:
    pass

# And which these do.
try:
    name_of(None, True)
except AttributeError:
    reveal_type("caught")

try:
    name_of(None, True)
except Exception:
    reveal_type("caught")

# `TypeError`, caught: a wrong call, so a warning all the same.
try:
    double(1, 2)
except TypeError:
    reveal_type("caught")



# A `with` that expects a failure.
import pytest

with pytest.raises(TypeError):
    double("two")
