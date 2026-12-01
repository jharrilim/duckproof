class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y
from unseen import unknown_flag, unknown_count  # code the checker cannot see

class Flat:
    def __init__(self, x):
        self.x = x


class Empty:
    pass


# An attribute read on only some paths is optional: `Flat` has no `y` and is accepted.
def describe(shape, verbose):
    if verbose:
        return shape.y
    return shape.x


reveal_type(describe)
describe(Flat(1), False)
describe(Empty(), False)
reveal_type(describe(Point(1, 2), True))


# A path that handles `None` makes `None` acceptable.
def x_or_zero(point):
    if point is None:
        return 0
    return point.x


reveal_type(x_or_zero)
reveal_type(x_or_zero(None))
reveal_type(x_or_zero(Flat(3)))
x_or_zero(Empty())


# A path that raises does not: `None` is still rejected.
def checked(point):
    if point is None:
        raise ValueError("no point")
    return point.x


reveal_type(checked)
checked(None)


# `hasattr` guards the read, so only `x` is required.
def y_or_x(shape):
    if hasattr(shape, "y"):
        return shape.y
    return shape.x


reveal_type(y_or_x)
reveal_type(y_or_x(Flat(7)))
reveal_type(y_or_x(Point(7, 8)))


# Requirements propagate through calls.
def outer(thing):
    return checked(thing)


reveal_type(outer)
outer(Empty())


# Types from different paths join; a known condition selects its branch.
def pick(flag):
    if flag:
        value = Point(1, 2)
    else:
        value = None
    return value


reveal_type(pick(unknown_flag))
reveal_type(pick(True))
maybe = pick(unknown_flag)
if maybe is not None:
    reveal_type(maybe)
reveal_type(maybe.x if maybe else 0)


# Loops widen what they change.
def count(n):
    i = 0
    while i < n:
        i = i + 1
    return i


reveal_type(count(3))


# A loop is inferred until its state stops changing: `C` only appears on the third iteration.
class A:
    pass


class B:
    pass


class C:
    pass


def rotate(n):
    value = None
    while n:
        if value is None:
            value = A()
        elif isinstance(value, A):
            value = B()
        else:
            value = C()
    return value


reveal_type(rotate(unknown_count))
