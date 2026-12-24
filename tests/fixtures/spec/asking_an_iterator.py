# Going through an object (8.3, data model 3.3.7, Library Reference "Iterator Types"): its
# `__iter__` is called once, and what that gives is asked for an item, with `__next__`, before each
# round. The round it raises `StopIteration` is the end, and what it did before raising is done.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import sys


class Row(object):
    pass


class Countdown(object):
    def __init__(self, left):
        self.left = left
        self.done = False
        self.note = "a"

    def __iter__(self):
        return self

    def __next__(self):
        if self.left == 0:
            self.done = True
            raise StopIteration
        self.left -= 1
        return self.note


class Counted(object):
    calls = 0

    def __iter__(self):
        self.calls += 1
        return iter(Countdown(2))


# --- `__iter__` is called once, whatever goes through the object.
once = Counted()
for item in once:
    reveal_type(item)  # expect: Literal["a"]
reveal_type(once.calls)  # expect: Literal[1]
once = Counted()
list(once)
reveal_type(once.calls)  # expect: Literal[1]
once = Counted()
set(once)
reveal_type(once.calls)  # expect: Literal[1]
once = Counted()
[item for item in once]
reveal_type(once.calls)  # expect: Literal[1]

# --- What `__next__` does is done, that of the last time too.
steps = Countdown(2)
for item in steps:
    pass
reveal_type(steps.done)  # expect: Literal[True]
reveal_type(steps.left)  # expect: Literal[0]
steps = Countdown(2)
list(steps)
reveal_type(steps.done)  # expect: Literal[True]

# --- It is asked again after each round, for what the round left.
steps = Countdown(2)
for item in steps:
    reveal_type(item)  # expect: str
    steps.note = "b"


# --- One of several iterators: what either gives.
class Cached(object):
    def __init__(self, ready):
        self.ready = ready

    def __iter__(self):
        if self.ready:
            return iter([Row()])
        return Fresh()


class Fresh(object):
    left = 1

    def __iter__(self):
        return self

    def __next__(self):
        if not self.left:
            raise StopIteration
        self.left = 0
        return Row()


for row in Cached(len(sys.argv) > 5):
    reveal_type(row)  # expect: Row
for row in Cached(True):
    reveal_type(row)  # expect: Row
reveal_type(list(Cached(len(sys.argv) > 5))[0])  # expect: Row
