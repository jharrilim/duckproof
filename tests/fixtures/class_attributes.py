# Reading an attribute from a class itself that neither it nor a class it inherits from has.
import enum
from unseen import Base  # code the checker cannot see


class Shape:
    sides = 0

    def __init__(self, name):
        self.name = name

    @classmethod
    def square(cls):
        return cls("square")


class Triangle(Shape):
    sides = 3


print(Triangle.sides, Shape.square().name, Triangle.mro, Triangle.__name__)
Triangle.sieds                        # error: misspelled
Shape.name                            # error: only instances get `name`, in `__init__`
Shape.sqaure()                        # error: misspelled


# Given the attribute from outside, anywhere in the project: not known to lack it.
class Registry:
    pass


Registry.handlers = []
print(Registry.handlers)


def register(cls):
    setattr(cls, "registered", True)
    return cls


class Plugin:
    pass


register(Plugin)
print(Plugin.registered)


# A class with a base or metaclass outside the project, or slots, may have anything.
class Colour(enum.Enum):
    RED = 1


class Custom(Base):
    pass


class Slotted:
    __slots__ = ("x",)


print(Colour.RED, Custom.anything, Slotted.x)
