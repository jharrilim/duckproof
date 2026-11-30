class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y


class Flat:
    def __init__(self, x):
        self.x = x


def slope(coords):
    return coords.x / coords.y


# A list is the join of what is in it, and iterating gives that back.
points = [Point(1, 2), Point(3, 4)]
reveal_type(points)
for point in points:
    reveal_type(slope(point))

shapes = [Point(1, 2), Flat(1)]
reveal_type(shapes)
for shape in shapes:
    slope(shape)

# A tuple is tracked element by element.
pair = (1, "a")
reveal_type(pair)
reveal_type(pair[0])
reveal_type(pair[-1])
reveal_type(len(pair))
pair[2]
number, text = pair
reveal_type(text)

# Lists, sets and dicts grow as things are put in them.
empty = []
reveal_type(empty)
for nothing in empty:
    nothing.anything

names = []
names.append("ann")
reveal_type(names)
names.append("bob")
reveal_type(names)
reveal_type(names[0])

ages = {"ann": 30}
ages["bob"] = 41
reveal_type(ages)
reveal_type(ages["ann"])
reveal_type(ages.get("cat"))
for name, age in ages.items():
    reveal_type(age)

tags = {"a", "b"}
tags.add(3)
reveal_type(tags)

# A method we do not know may put anything in.
names.mystery()
reveal_type(names)


# Element types flow through calls.
def total(numbers):
    result = 0
    for number in numbers:
        result += number
    return result


reveal_type(total([1, 2, 3]))
reveal_type(total([1.5, 2]))
