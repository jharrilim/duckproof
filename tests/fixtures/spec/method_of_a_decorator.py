# A decorator is called with the function, and the name holds what it gives back (8.7). Where that
# calls the function with what it is called with, or is a property that does (3.3.2.2), the body has
# the object as its first argument, as with no decorator.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from functools import lru_cache, partial, wraps


def outcome(call):
    try:
        return call()
    except AttributeError:
        return "raised"


def logged(method):
    @wraps(method)
    def inner(self, *args, **kwargs):
        return method(self, *args, **kwargs)

    return inner


def passed_on(method):
    def inner(*args, **kwargs):
        return method(*args, **kwargs)

    return inner


def marked(text):
    def mark(method):
        method.text = text
        return method

    return mark


class Shown(property):
    def __init__(self, fget=None, shown=None):
        self.shown = shown
        property.__init__(self, fget=fget)

    def __get__(self, obj, owner=None):
        if obj is None:
            return self.shown
        return property.__get__(self, obj, owner)


def displayed(fget=None, shown=None):
    if fget is None:
        return partial(displayed, shown=shown)
    return Shown(fget=fget, shown=shown)


class Account:
    def __init__(self):
        self.owner = "o"

    @logged
    def of_logged(self):
        return self.ownr

    @passed_on
    def of_passed_on(self):
        return self.owwner

    @marked("m")
    def of_marked(self):
        return self.owneer

    @lru_cache
    def of_cached(self):
        return self.onwer

    @Shown
    def of_shown(self):
        return self.ownerr

    @displayed(shown="s")
    def of_displayed(self):
        return self.ovner

    @logged
    def right(self):
        return self.owner


logged_one = outcome(Account().of_logged)
reveal_type(logged_one)  # expect: Literal["raised"]

passed_one = outcome(Account().of_passed_on)
reveal_type(passed_one)  # expect: Literal["raised"]

marked_one = outcome(Account().of_marked)
reveal_type(marked_one)  # expect: Literal["raised"]

cached_one = outcome(Account().of_cached)
reveal_type(cached_one)  # expect: Literal["raised"]

shown_one = outcome(lambda: Account().of_shown)
reveal_type(shown_one)  # expect: Literal["raised"]

displayed_one = outcome(lambda: Account().of_displayed)
reveal_type(displayed_one)  # expect: Literal["raised"]

reveal_type(Account.of_shown)  # expect: None

right_one = outcome(Account().right)
reveal_type(right_one)  # expect: Literal["o"]
