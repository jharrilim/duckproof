# `staticmethod`, `classmethod` and `property`: what reading the attribute gives.
import sys


class Circle:
    count = 0

    def __init__(self, radius):
        self.radius = radius

    @staticmethod
    def unit_area(scale):
        return scale.factor

    @classmethod
    def unit(cls):
        return cls(1)

    @classmethod
    def scaled(cls, by):
        return cls(by.factor)

    @property
    def diameter(self):
        return self.radius

    @property
    def label(self):
        return "circle"

    def describe(self):
        return self.label


class Scale:
    factor = 2


# A static method is the function, whether read from the class or from an object.
reveal_type(Circle.unit_area)
reveal_type(Circle(1).unit_area)
reveal_type(Circle.unit_area(Scale()))
Circle.unit_area(None)                # error: `None` has no `factor`
Circle.unit_area()                    # error: missing `scale`
Circle(1).unit_area(Scale(), 2)       # error: one too many

# A class method is bound to the class it is read through.
made = Circle.unit()
reveal_type(made)                     # Circle
reveal_type(made.radius)
reveal_type(Circle(3).unit().radius)
Circle.unit(1)                        # error: takes nothing but the class
Circle.scaled(None)                   # error: `None` has no `factor`


class Ring(Circle):
    def __init__(self, radius):
        self.radius = radius
        self.hole = 1


reveal_type(Ring.unit())              # Ring: the class it was called on
reveal_type(Ring.unit().hole)

# Reading a property runs its getter.
circle = Circle(4)
reveal_type(circle.diameter)          # Literal[4]
reveal_type(circle.label)
reveal_type(circle.describe())
circle.diameter()                     # error: an `int` is not callable
reveal_type(Circle.diameter)          # the property itself: Unknown


# A property comes before what the object has under the name, and may be given a setter.
class Account:
    def __init__(self):
        self._balance = 0
        self.log = None

    @property
    def balance(self):
        return self._balance

    @balance.setter
    def balance(self, value):
        self._balance = value
        self.log = sys


account = Account()
reveal_type(account.balance)          # Literal[0]
account.balance = 5                   # runs the setter, which is not followed
reveal_type(account.balance)
reveal_type(account.log)


# What a getter does is seen.
class Lazy:
    def __init__(self):
        self.loaded = False

    @property
    def value(self):
        self.loaded = True
        return 1


lazy = Lazy()
lazy.value
reveal_type(lazy.loaded)              # Literal[True]


# Made by calling them, without the `@`.
class Plain:
    def helper(x):
        return x

    def make(cls):
        return cls()

    helper = staticmethod(helper)
    make = classmethod(make)


reveal_type(Plain.helper(3))
reveal_type(Plain.make())
