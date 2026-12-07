# Calls through `self` in a function or lambda nested in a method are checked against the
# class's method, as calls in the method itself are: `self` is the method's.
class Registry(object):
    def __init__(self):
        self.items = {}

    def add(self, item, name=None):
        self.items[name or item] = item
        return item

    def register(self, name=None):
        def decorator(f):
            self.add(f, name, 3)  # error: add takes 1 to 2 positional arguments
            return f
        return decorator

    def later(self):
        return lambda item: self.add(item, label=item)  # error: unexpected keyword `label`

    def deeper(self):
        def outer():
            def inner():
                return self.add()  # error: add is missing `item`
            return inner
        return outer

    # Another name for `self` is `self`.
    def aliased(self):
        me = self
        return me.add(1, 2, 3)  # error: add takes 1 to 2 positional arguments

    # Not when the nested function has a `self` of its own, binds one, or the method binds
    # `self` to something else: then it may be another object.
    def shadowed(self):
        def inner(self):
            return self.add(1, 2, 3)
        return inner

    def rebound(self, other):
        def inner():
            return self.add(1, 2, 3)
        self = other
        return inner


# `getattr(Class, name)` with a name not written out reads some attribute of the class. That
# does not change the class, so calls through `self` in its methods are still checked; what it
# gives may be called anywhere.
class App(object):
    def route(self, path):
        return self.install(path, path)  # error: install takes 1 positional argument

    def install(self, plugin):
        return plugin


def relay(name):
    method = getattr(App, name)
    return method


relay(input())
reveal_type(App().install("p"))  # Literal["p"]
