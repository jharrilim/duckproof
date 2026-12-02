# What a file that does not parse defines is not known: nothing is said of it.
import legacy
from legacy import Point, size

Point(1, 2).shifted((1, 1))
legacy.Point(1, 2).norm()
print(size("setup.py"), legacy.missing)


def area(shape):
    return shape.width * shape.height


area(None)                                # error: still checked, since this file parses
