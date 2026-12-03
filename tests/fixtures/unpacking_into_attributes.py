# Unpacking into attributes and items (`self.x, self.y = x, y`). Before, such a statement was
# not modelled: an `__init__` with one made every instance of its class `Unknown`, so nothing
# called on an instance was checked.


class Point(object):
    def __init__(self, x, y):
        self.x, self.y = x, y

    def shifted(self, d, scale=1):
        dx, dy = d
        return Point(self.x + dx * scale, self.y + dy * scale)


p = Point(1, 2)
reveal_type(p)  # Point
reveal_type(p.x)  # Literal[1]
reveal_type(p.y)  # Literal[2]
reveal_type(p.shifted((3, 4)).x)  # Literal[4]
p.shifted(5)  # error: `5` is not iterable


class Span(object):
    def __init__(self, start, end, label):
        self.label, (self.start, self.end) = label, (start, end)


s = Span(1, 2.5, "s")
reveal_type(s.start)  # Literal[1]
reveal_type(s.end)  # Literal[2.5]
reveal_type(s.label)  # Literal["s"]


# Python sets the targets left to right, each object read just before it is set: `old.v` is
# set before `b` is rebound to `c`.
class Box(object):
    pass


b = Box()
c = Box()
c.v = "c"
old = b
b.v, b = 1, c
reveal_type(old.v)  # Literal[1]
reveal_type(c.v)  # Literal["c"]

totals = {}
totals["a"], totals["b"] = 1, 2
reveal_type(totals)  # dict[str, int]


class Pair(object):
    def __init__(self, both):
        self.first, self.second = both


def pair(n):
    return Pair(n)


pair((1, 2))
pair(3)  # error: `3` is not iterable
