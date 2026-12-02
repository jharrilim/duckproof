# Python 2 that does not parse even as Python 2 (a parenthesis is missing): what is recovered of
# it is not the program. Only its syntax errors are reported, not names or attributes the
# misreading loses.
import os


class Point(object):
    def __init__(self, x, y):
        self.x = x
        self.y = y

    def shifted(self, (dx, dy):
        return Point(self.x + dx, self.y + dy)

    def norm(self):
        print "norm"
        return self.x ** 2 + self.y ** 2


def size(path):
    return os.path.getsize(path) + 10L


Point(1, 2).norm()
