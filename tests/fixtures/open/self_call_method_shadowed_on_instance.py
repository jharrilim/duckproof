# `self.method(...)` is checked against the class's method although the instance (or a subclass's
# instance) has its own attribute of that name, which is what Python calls.
import sys


class Handler:
    def __init__(self, callback=None):
        # an ordinary "strategy" attribute that shadows the method of the same name
        self.emit = callback or (lambda record, level: (record, level))

    def emit(self, record):
        return record

    def handle(self):
        return self.emit("r", 2)      # pycheck: error[type::arity] `emit` takes 1 positional argument(s) but 2 were given.  Python: fine


print(Handler().handle())


class Reader:
    def read(self, source):
        return source.name

    def run(self):
        return self.read(None)        # pycheck: error[type::duck-constraint] `None` cannot be passed as `source`.  Python: fine (returns 5)


class StubReader(Reader):
    def __init__(self):
        self.read = lambda source: 5  # set on the instance, by a subclass


print(StubReader().run())


class Plain:
    def m(self, a):
        return a

    def call(self):
        return self.m(1, 2)           # pycheck: error[type::arity].  Python: fine (3)


p = Plain()
p.m = lambda a, b: a + b              # set from outside the class
print(p.call())


class Dyn:
    def m(self, x):
        return len(x)

    def call(self):
        return self.m(None)           # pycheck: error[type::duck-constraint] `None` ... does not define `__len__`.  Python: fine (4)


class DynSub(Dyn):
    def __getattribute__(self, name):
        if name == "m":
            return lambda x: 4
        return object.__getattribute__(self, name)


print(DynSub().call())
