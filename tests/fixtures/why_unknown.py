# With `duckproof check --why`, `reveal_type` says why each object in what it shows was given up
# on: where, what did it, and through which calls. A value that is not known, and not an object,
# is said to be one.
from unseen import register, render


class Holder(object):
    def __init__(self):
        self.items = []


holder = Holder()
render(holder)
reveal_type(holder)


def keep(kept):
    register(kept)


def fill(filled):
    keep(filled)


other = Holder()
fill(other)
reveal_type(other)

value = render(1)
reveal_type(value)
