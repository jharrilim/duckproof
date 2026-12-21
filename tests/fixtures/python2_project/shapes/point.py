# Python 2: its statements and forms are read as the Python 3 code that does the same, and the
# module is checked like any other.
import sys

ORIGIN_MODE = 0644
LIMIT = 10L + 0xFFL
DIGITS = ur"\d+"
HELP = "Saved in C:\Users\shapes"     # `\U` is no escape in Python 2's `str`


class Point(object):
    def __init__(self, x, y):
        self.x = x
        self.y = y

    # A tuple parameter: unpacked at the start of the body.
    def shifted(self, (dx, dy), scale=1):
        """The point, moved."""
        return Point(self.x + dx * scale, self.y + dy * scale)

    def __repr__(self):
        return "Point(%s, %s)" % (`self.x`, `self.y`)

    def show(self, out=sys.stdout):
        print >>out, "point:", self,
        print
        print self.x <> self.y
        print self.nmae                 # warning: never set; said where it is run too, below


def parse(text):
    if not text:
        raise ValueError, "empty"
    try:
        x, y = text.split(",")
    except ValueError, e:
        raise ValueError, ("bad point", text), sys.exc_info()[2]
    return Point(int(x), int(y))


# `async` is a name in Python 2.
def fetch(url, async=False):
    return url, async


by_y = lambda (x, y): y
Point(1, 2).shifted((1, 1)).show()     # warning: `show` reads `nmae`; not an error, as `out` is only declared
Point(1, 2).shifted((1, 1), 2, 3)       # error: too many arguments
Point(1, 2).shifted(5)                  # error: a number cannot be unpacked into `(dx, dy)`
print sys.maxint                        # not reported: Python 2's `sys` has it
