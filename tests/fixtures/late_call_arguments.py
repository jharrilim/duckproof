# A call to a function the module defines further down is checked once the module has run:
# its arguments too, where what they are is known at the call (`None`, a number, a string).
import functools


def early():
    return total(None)  # error: `None` is missing attribute `days`


class Report(object):
    def age(self):
        return total(None)  # error: `None` is missing attribute `days`

    # What a number lacks rests on its stub: a warning, as where the call is checked at once.
    def count(self):
        return total(3)  # warning: `3` is missing attribute `days`

    def label(self):
        return flatten(None)  # error: `in` cannot look through `None`


def total(td):
    return td.days * 86400 + td.seconds


def flatten(pattern):
    if "(" not in pattern:
        return pattern
    return pattern.replace("(", "(?:")


# Inside a `try` that catches what the call raises: not reported.
def tolerant():
    try:
        return total(None)
    except AttributeError:
        return 0


# A value the call site does not know: nothing to say.
def passing(value):
    return total(value)


# Required only because a stub says so: a warning, as for a call checked where it is made.
def wraps_later():
    return wrap(None)  # warning: rests on the stub of `update_wrapper`


def wrap(func):
    def wrapper(*args):
        return func(*args)

    return functools.update_wrapper(wrapper, func)
