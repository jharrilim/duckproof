# With `--why`, a variable that holds a value not known says where it was given it: what was
# called, or what an attribute was read from, a few steps back.
import functools
import hashlib

from somewhere import make

sha256 = functools.partial(hashlib.sha256, usedforsecurity=False)


class Store:
    def load(self, key):
        return make(key)


def through_a_parameter(thing):
    built = thing.make().build()
    reveal_type(built)


def through_a_function():
    made = make()
    reveal_type(made)
    again = made
    reveal_type(again)


def through_a_method(store: Store):
    loaded = store.load("k")
    reveal_type(loaded)


def known_after_all():
    value = make()
    value = 1
    reveal_type(value)
