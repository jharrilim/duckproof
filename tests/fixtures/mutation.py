from library import shuffle_in_place, unknown_flag


class Flat:
    def __init__(self, x):
        self.x = x


class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y


def slope(coords):
    return coords.x / coords.y


# Two names for one list: a change through either is seen through both.
shapes = [Flat(1)]
alias = shapes
alias.clear()
alias.append(Point(1, 2))
reveal_type(shapes)
for shape in shapes:
    slope(shape)


# A function changes the list it is given.
def add_point(target):
    target.append(Point(3, 4))


points = []
add_point(points)
reveal_type(points)


# Replacing an element may remove the only one of its kind. Here which items the list holds is
# known one by one, so what is left is known too: the `Point` alone.
def upgrade(target):
    target[0] = Point(1, 2)


others = [Flat(1)]
upgrade(others)
reveal_type(others)
for other in others:
    slope(other)

# Removing one from a list whose items are known: `pop()` takes the last, and what is left is
# known too.
mixed = [Flat(1), Point(1, 2)]
for item in mixed:
    slope(item)
mixed.pop()
reveal_type(mixed)
for item in mixed:
    slope(item)  # error: `Flat` has no `y`


# A list reached through an attribute is the same list.
class Basket:
    def __init__(self):
        self.items = []

    def add(self, item):
        self.items.append(item)


basket = Basket()
contents = basket.items
basket.add("apple")
reveal_type(contents)

# When it is not known which list is changed, nothing is claimed about either candidate.
left = [1]
right = [2]
either = left if unknown_flag else right
either.append("x")
reveal_type(either)
reveal_type(left)

# A copy is a different list.
original = [1]
duplicate = original.copy()
duplicate.append("x")
reveal_type(original)

# Code we cannot see may do anything to a list it is given; known builtins do not.
numbers = [1, 2]
reveal_type(sorted(numbers))
reveal_type(numbers)
shuffle_in_place(numbers)
reveal_type(numbers)
