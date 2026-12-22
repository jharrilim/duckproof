# A method is called with its object as the first positional argument (3.2, "Instance methods"):
# one written with only `*args` finds it there, and one written with no parameters takes no call.
class A:
    def rest(*args, **kwargs):
        return len(args)

    async def later(*args):
        return args

    def none():
        return 1


a = A()
a.rest(1, 2)
a.rest(1, b=2)


def through(a: A):
    a.rest(1)
    a.later(1)
    a.none()


# `rest` was handed `a` in `args`, and is followed there: it changes nothing, so `none` is the class's.
a.none()
A().none()


# What a decorator gives is what the class holds: a wrapper taking `*args` is given the object
# there, and hands it on to the method it wraps.
def logged(method):
    def wrapper(*args, **kwargs):
        return method(*args, **kwargs)

    return wrapper


class Store:
    @logged
    def put(self, key):
        return key


reveal_type(Store().put("k"))
Store().put("k", colour=1)


# Called through `self` in the class, it is followed with an object only declared to be of the
# class: what it finds fails is a warning. `@wraps(method)` gives back the wrapper itself.
from functools import wraps


def timed(method):
    @wraps(method)
    def wrapper(*args, **kwargs):
        return method(*args, **kwargs)

    return wrapper


class Cache:
    @timed
    def get(self, key):
        return key

    def refresh(self):
        self.get("k", colour=1)
        return self.get("k")
