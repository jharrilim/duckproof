# A call raises what the function raises on the path its arguments take (8.4). One that tests an
# argument and raises on purpose (`if obj is None: raise LookupError(...)`) does that, not the
# failure its requirement of the argument names. Around a handler that catches what the function
# raises, such a call is followed, and what it does is found there.
import random


class Box:
    def get(self, key):
        return key


def lookup(obj, key):
    if obj is None:
        raise LookupError("nothing to look in")
    return obj.get(key)


def maybe_box():
    return Box() if random.random() > 0.5 else None


def no_handler():
    # Fails for `None`, which it may never be: a warning.
    return lookup(maybe_box(), 1)


def handled():
    # `LookupError` is what `lookup` raises for `None`, and it is caught here.
    try:
        return lookup(maybe_box(), 1)
    except LookupError:
        return None


def handled_by_a_base():
    try:
        return lookup(maybe_box(), 1)
    except Exception:
        return None


def other_handler():
    # `ValueError` does not catch `LookupError`: still said.
    try:
        return lookup(maybe_box(), 1)
    except ValueError:
        return None


def wrong_object():
    # Followed: reading `get` of a string raises `AttributeError`, which is not caught.
    try:
        return lookup("text", 1)
    except LookupError:
        return None
