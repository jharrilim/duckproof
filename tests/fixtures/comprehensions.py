class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y


class Empty:
    pass


points = [Point(1, 2), Point(3, 4)]

# A comprehension is a loop that collects what each iteration produces.
reveal_type([point.x for point in points])
reveal_type({point.x for point in points})
reveal_type({point.x: point for point in points})
reveal_type([x + y for x, y in [(1, 2), (3, 4)]])
reveal_type([a * b for a in [1, 2] for b in [1.5]])
reveal_type([n for n in [1, 2, 3] if n > 1])
reveal_type([n for n in []])

# Its variables are its own.
point = "outside"
names = [point.x for point in points]
reveal_type(point)


# Reading from a parameter inside one is a requirement like any other.
def xs(shapes):
    return [shape.x for shape in shapes]


def labelled(shapes, label):
    return {label(shape): shape.x for shape in shapes if shape.visible}


reveal_type(xs)
reveal_type(labelled)
reveal_type(xs(points))
xs([Empty()])
xs(5)

# A comprehension does not make what it reads unknown.
reveal_type(points)

# A generator expression is consumed by what it is passed to.
reveal_type(sum(point.x for point in points))
reveal_type(list(point.y for point in points))
reveal_type(any(point.x > 2 for point in points))

# A lambda is a function.
double = lambda n: n * 2
reveal_type(double)
reveal_type(double(4))
double(1, 2)

offset = 10
shifted = lambda n: n + offset
reveal_type(shifted(1))


def apply(function, value):
    return function(value)


reveal_type(apply(lambda point: point.y, points[0]))
apply(lambda: 1, 2)

# Key functions, `map` and `filter` call what they are given with the elements.
reveal_type(sorted(points, key=lambda point: point.x))
reveal_type(max(points, key=lambda point: point.y))
reveal_type(min([1, 2], default=None))
reveal_type(list(map(lambda point: point.x, points)))
reveal_type(list(filter(lambda point: point.x > 1, points)))
