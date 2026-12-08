# With `duckproof check --why`, `reveal_type` says why each object in what it shows was given up
# on: where, what did it, and through which calls. A value that is not known, and not an object,
# is said to be one.
import os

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


def churn():
    pair = 0
    while os.environ.get("DUCKPROOF_FIXTURE_UNSET"):
        pair = (pair,)


# Where paths join, an object given up on on one of them is said to be given up on where that
# path did it: here the second call, not the first.
first = [1]
if os.environ.get("DUCKPROOF_FIXTURE_UNSET"):
    churn()
second = [1]
if os.environ.get("DUCKPROOF_FIXTURE_UNSET"):
    pass
else:
    churn()
reveal_type(second)

# A loop that does not settle forgets what every variable holds, with every object: a value it
# made unknown is said to be one, and where that may have happened is marked.
third = [1]
churn()
reveal_type(third)
