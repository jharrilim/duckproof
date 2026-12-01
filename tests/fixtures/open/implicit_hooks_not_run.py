# Methods Python calls implicitly that the checker neither runs nor forgets. Each one sets a
# global that the checker then still takes to be exactly `None`, so reading from it is an error.
import sys

a = None; b = None; c = None; d = None
e = None; f = None; g = None; h = None


class Typed:
    def __class_getitem__(cls, item):         # `Typed[int]`
        global a
        a = sys
        return cls


Typed[int]
a.argv                                        # pycheck: error[type::missing-attribute] `None` has no attribute `argv`.  Python: fine


class Cache(dict):
    def __missing__(self, key):               # `cache[key]` on a dict subclass
        global b
        b = sys
        return 1


Cache()["k"]
b.argv                                        # pycheck: error[type::missing-attribute].  Python: fine


class Lazy:
    def __getattr__(self, name):              # run by `hasattr`
        global c
        c = sys
        raise AttributeError(name)


hasattr(Lazy(), "missing")
c.argv                                        # pycheck: error[type::missing-attribute].  Python: fine


class Stream:
    def write(self, text):                    # run by `print(..., file=...)`
        global d
        d = sys


print("x", file=Stream())
d.argv                                        # pycheck: error[type::missing-attribute].  Python: fine


class Total:
    def __add__(self, other):                 # run by `sum(..., start)`
        global e
        e = sys
        return self


sum([1], Total())
e.argv                                        # pycheck: error[type::missing-attribute].  Python: fine


class Digits:
    def __index__(self):                      # run by `round(x, n)`
        global f
        f = sys
        return 1


round(1.5, Digits())
f.argv                                        # pycheck: error[type::missing-attribute].  Python: fine


class Resource:
    def __del__(self):                        # run when the last reference goes (CPython: at once)
        global g
        g = sys


def use_resource():
    r = Resource()


use_resource()
g.argv                                        # pycheck: error[type::missing-attribute].  Python: fine


def pick_meta():
    global h
    h = sys
    return type


class Made(metaclass=pick_meta()):            # the `metaclass=` expression is not evaluated
    pass


h.argv                                        # pycheck: error[type::missing-attribute].  Python: fine
