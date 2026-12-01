# A call that fails inside the function, for the arguments it is given.
class Empty:
    pass
from unseen import unknown_flag  # code the checker cannot see

class Point:
    def __init__(self, x):
        self.x = x


# Which attribute is read depends on an argument, so neither is required of every caller.
def describe(shape, verbose):
    if verbose:
        return shape.y
    return shape.x


reveal_type(describe)
describe(Empty(), False)
reveal_type(describe(Point(1), False))
describe(Point(1), True)


# Through a function it calls. This one the definition alone shows, as before.
def helper(thing):
    return thing.name


def outer(thing):
    return helper(thing)


outer(Empty())


# An operator, with the operands this call gives it.
def add(a, b):
    return a + b


add(1, "s")
reveal_type(add(1, 2))
reveal_type(add("a", "b"))


# A method, on the object this call is made on.
class Account:
    def __init__(self, owner):
        self.owner = owner

    def label(self):
        return self.owner.name


Account(Empty()).label()
Account(None).label()


# Only what is reached however the call goes is an error. Past a test whose outcome is not
# known, the call may fail or may not: a warning.
def guarded(thing, flag):
    if flag:
        return 0
    return thing.name


reveal_type(guarded(Empty(), True))
guarded(Empty(), False)
guarded(Empty(), unknown_flag)


# Nor is what is inside a loop, which may not run.
def each(items):
    for item in items:
        item.name
    return 1


reveal_type(each([]))
