# Calls the checker could not check where they are made, checked once the module has run.
from framework import register


# A function called before the module has defined it: checked against the function the name
# holds at the end, when nothing rebinds the name.
def total(items):
    return add_all(items, 0, 1)  # error: add_all takes 2 positional arguments


def add_all(items, start):
    return sum(items, start)


# A function calling itself: its own name is not bound yet while its body is inferred.
def countdown(n):
    if n:
        return countdown(n - 1, 2)  # error: countdown takes 1 positional argument
    return 0


# Inside a `try` that catches `TypeError`, a wrong call may be on purpose: a warning, not an
# error.
def tolerant(items):
    try:
        return add_all(items, 0, 1)
    except TypeError:
        return None


# Rebound elsewhere: which function the name holds when the call runs is not known.
def later():
    return helper(1, 2)


def helper(a):
    return a


def rebind():
    global helper
    helper = lambda a, b: a


# A class whose name a function passed to unseen code reads, before the class is defined.
# That code may make an object of it, which does not change the class: its methods' calls
# through `self` are still checked.
@register
def handler():
    return Point(1)


class Point(object):
    def __init__(self, x):
        self.x = x

    def moved(self, dx):
        return self.shifted(dx, 0)  # error: shifted takes 1 positional argument

    def shifted(self, dx):
        return Point(self.x + dx)



# A function of the project's has no attribute nothing gives it: passing one where an object
# with `pop` is needed fails, as passing a number does. So does passing itself.
def factory_of(f, kwargs):
    return kwargs.pop("factory", dict)


def merge(**kwargs):
    return factory_of(kwargs, merge)  # error: `merge` has no `pop`


def split(seqs):
    middle = len(seqs) // 2
    if middle > 1:
        return split(None)  # error: `None` has no `__len__`
    return middle


# A generator calling itself: what it requires is said, as for any call that makes one.
def halves(seqs):
    middle = len(seqs) // 2
    if middle > 1:
        for item in halves(None):  # warning: fails once the generator is gone through
            yield item
    yield middle
