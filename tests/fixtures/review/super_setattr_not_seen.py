# An immutable value object: `__setattr__` refuses assignment, and `__init__` stores its
# fields with `super().__setattr__(...)`. `object.__setattr__(self, "x", v)` is taken to set
# `x`, but `super().__setattr__("x", v)` is not, and a class with its own `__setattr__` is
# still believed to lack `x`, so reading it is a certain failure.
#
# was: error[type::failing-call] at line 21 ("this call fails: `Point` has no attribute `x`").
# Python:  prints 6.


class Point:
    def __init__(self, x):
        super().__setattr__("x", x)

    def __setattr__(self, name, value):
        raise AttributeError("Point is immutable")

    def double(self):
        return self.x * 2


print(Point(3).double())
