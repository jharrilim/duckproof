class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y


class Empty:
    pass


# Looping over a parameter requires it to be iterable, and how the loop uses each element is
# what the elements must provide.
def total_x(points):
    total = 0
    for point in points:
        total += point.x
    return total


reveal_type(total_x)
reveal_type(total_x([Point(1, 2), Point(3, 4)]))
total_x(5)
total_x(None)
total_x(Empty())
total_x([Empty()])
total_x((Point(1, 2), Empty()))


# An element attribute read on only some paths through the body is optional.
def slopes(shapes, flat):
    for shape in shapes:
        if flat:
            shape.x
        else:
            shape.x / shape.y


reveal_type(slopes)


# Loops nest.
def cells(table):
    for row in table:
        for cell in row:
            cell.value


reveal_type(cells)


# An element that is called must be callable.
def run_all(tasks):
    for task in tasks:
        task()


reveal_type(run_all)
run_all([1, 2])


# Leaving the loop early: the loop variable still says what the body used, but only the
# elements it gets to need it, so nothing is required of every element.
def find(items, wanted):
    for item in items:
        if item.name == wanted:
            return item
    return None


reveal_type(find)


# Unpacking iterates, and so do builtins that consume an iterable. `map` also calls.
def first(pair):
    head, tail = pair
    return head


def biggest(values):
    return max(values)


def apply_all(func, items):
    return list(map(func, items))


reveal_type(first)
reveal_type(biggest)
reveal_type(apply_all)
biggest(3)


# A loop behind an `isinstance` check is not a requirement.
def maybe_each(items):
    if isinstance(items, list):
        for item in items:
            item.x


reveal_type(maybe_each)


# An instance is iterable if its class says so.
class Bag:
    def __iter__(self):
        return iter([])


total_x(Bag())

# Looping over something that cannot be iterated.
for digit in 42:
    pass
