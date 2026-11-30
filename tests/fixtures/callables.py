# Calling a parameter requires it to be callable that way.
def apply(func, value):
    return func(value)


def add(a, b):
    return a + b


def double(x):
    return x * 2


reveal_type(apply)
reveal_type(apply(double, 4))
apply(add, 1)
apply(3, 1)
apply(None, 1)


# Keyword arguments are part of how it is called.
def call_named(func):
    return func(1, key=2)


def takes_key(a, key):
    return a + key


def no_key(a):
    return a


reveal_type(call_named)
reveal_type(call_named(takes_key))
call_named(no_key)


# A call behind `callable()` is not a requirement.
def maybe(func, value):
    if callable(func):
        return func(value)
    return value


reveal_type(maybe)
reveal_type(maybe(3, 1))


# Called differently on different paths: it must cope with both.
def either(func, flag):
    if flag:
        return func()
    return func(1)


reveal_type(either)


# A method call requires the method to be callable that way.
def run(job):
    return job.start(1)


class Job:
    def start(self):
        return "started"


class CountedJob:
    def start(self, count):
        return count


reveal_type(run)
reveal_type(run(CountedJob()))
run(Job())


# Classes are callable, and so are instances of a class with `__call__`.
class Scale:
    def __init__(self, factor):
        self.factor = factor

    def __call__(self, value):
        return value * self.factor


reveal_type(apply(Scale(3), 2))
reveal_type(apply(Scale, 2))
apply(Job(), 1)


# The requirement carries over when the parameter is passed on.
def outer(func):
    return apply(func, 1)


reveal_type(outer)
outer(add)

# Calling something that cannot be called.
number = 5
number()
Job()()
