from framework import Model


class Shape:
    sides = 0

    def __init__(self, name):
        self.name = name

    def describe(self):
        return self.name

    def area(self):
        return 0


# A subclass has what its bases have, and what it defines comes first.
class Square(Shape):
    sides = 4

    def __init__(self, size):
        super().__init__("square")
        self.size = size

    def area(self):
        return self.size * self.size


square = Square(3)
reveal_type(square.name)
reveal_type(square.size)
reveal_type(square.sides)
reveal_type(square.describe())
reveal_type(square.area())
square.missing
Square()


# The constructor and other methods are inherited.
class Blob(Shape):
    pass


blob = Blob("blob")
reveal_type(blob.name)
reveal_type(blob.area())
Blob()


# An instance of a subclass is an instance of its bases.
reveal_type(isinstance(square, Shape))
reveal_type(isinstance(square, Blob))


def name_of(shape):
    return shape.name


reveal_type(name_of(square))


# `super(Class, self)` and calling the base's method directly both work.
class Cube(Square):
    def __init__(self, size):
        super(Cube, self).__init__(size)
        self.faces = 6

    def area(self):
        return Square.area(self) * self.faces


cube = Cube(2)
reveal_type(cube.size)
reveal_type(cube.name)
reveal_type(cube.area())


# With several bases, attributes are found in Python's order.
class Named:
    label = "named"

    def describe(self):
        return "from Named"


class Tagged:
    label = "tagged"
    tag = "t"


class Both(Named, Tagged):
    pass


both = Both()
reveal_type(both.label)
reveal_type(both.tag)
reveal_type(both.describe())


# `super()` continues along the order of the object's own class.
class Loud(Shape):
    def describe(self):
        return "LOUD " + super().describe()


class LoudSquare(Loud, Square):
    pass


reveal_type(LoudSquare(1).describe())


# A base from outside the project may provide anything, so nothing is reported as missing.
class Record(Model):
    def __init__(self, key):
        self.key = key


record = Record(1)
reveal_type(record.key)
record.save()
reveal_type(isinstance(record, Shape))
