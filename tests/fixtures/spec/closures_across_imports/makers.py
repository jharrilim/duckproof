# Functions that close over what the calls that made them were given.
import sys


def counted(kind):
    count = 0

    def make():
        nonlocal count
        count += 1
        return kind

    def made():
        return count

    return make, made


def collector(label):
    items = []

    def add(item):
        items.append(item)
        return label

    def size():
        return len(items)

    return add, size


# `nonlocal` in a function inside the one returned, two calls away from the variable.
def nested(kind):
    state = "new"

    def outer():
        def inner():
            nonlocal state
            state = "used"

        inner()
        return kind

    def read():
        return state

    return outer, read


# `nonlocal` in a method of a class the call defines.
def classy(kind):
    state = "new"

    class Switch(object):
        def flip(self):
            nonlocal state
            state = "flipped"
            return kind

    def read():
        return state

    return Switch(), read


# A variable the call itself binds twice: the function reads what it held at the end.
def twice(flag):
    kind = "first"

    def read():
        return kind

    if flag:
        kind = "second"
    return read


# As django's `lazy` does: a class whose methods are named by the class it stands in for.
def lazy(func, *resultclasses):
    class Proxy(object):
        prepared = False

        def __init__(self, args):
            self.args = args
            if not self.prepared:
                self.prepare()
            self.prepared = True

        @classmethod
        def prepare(cls):
            for resultclass in resultclasses:
                for type_ in resultclass.mro():
                    for method_name in type_.__dict__.keys():
                        if hasattr(cls, method_name):
                            continue
                        setattr(cls, method_name, cls.promise(method_name))

        @classmethod
        def promise(cls, method_name):
            def wrapper(self, *args, **kw):
                return getattr(func(*self.args), method_name)(*args, **kw)

            return wrapper

    def make(*args):
        return Proxy(args)

    return make


def kept(handler):
    def call(*args):
        return handler

    return call


make, made = counted("widget")
add, size = collector("items")
use, used = nested("nested")
switch, flipped = classy("classy")
read_twice = twice(True)
text = lazy(lambda value: value, str)
handler = kept("handler")
known_to_outside = kept(sys.stdout)
