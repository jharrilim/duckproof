# A global bound more than once, all before the function that reads it; and an object handed back by one that
# found what it is.
import inspect
import sys


def checked(given):
    if given is None:
        given = inspect.signature(checked)
    if not isinstance(given, inspect.Signature):
        return None, False
    return given, None


if hasattr(sys, "pypy_version_info"):
    checked_first = checked

    def checked(given):
        return checked_first(given)


def count(given=None):
    signature, answer = checked(given)
    if signature is None:
        return answer
    return sum(1 for p in signature.parameters.values() if p.kindred is None)


def names(given=None):
    signature, answer = checked(given)
    if signature is None:
        return answer
    return list(signature.parametres)


mode = None
mode = "fast"


def louder():
    return mode.uper()
