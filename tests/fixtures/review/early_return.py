import sys


class Box:
    def __init__(self):
        self.v = 1


g = Box()
n = 1


def f(c):
    global n
    if c:
        g.v = "s"
        n = "s"
        return
    return


f(len(sys.argv) > 0)
reveal_type(g.v)
reveal_type(n)

h = Box()


def make(c):
    b = Box()
    if c:
        b.v = "s"
        return b
    return b


reveal_type(make(len(sys.argv) > 0).v)
