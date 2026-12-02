# A call through `self` is not checked when the method may have been replaced on the object.
# A method of another class that assigns the name on its own `self` gives it to objects of
# that class only.


class Table:
    def __init__(self, name):
        self._path = (name,)


class JSONMethods:
    def _path(self, keys):
        return [k for k in keys]

    def insert(self):
        return self._path(None)  # error: `None` is not iterable


# Assigned by a method of a class the object may also be of: it may have replaced the method.
class Cache:
    def reset(self):
        self.lookup = None


class Finder:
    def lookup(self, names):
        return [n for n in names]

    def find(self):
        return self.lookup(None)  # not reported


class CachedFinder(Finder, Cache):
    pass


# Assigned on `self` outside a method: that may be any object.
def install(self):
    self.render = None


class Page:
    def render(self, parts):
        return [p for p in parts]

    def show(self):
        return self.render(None)  # not reported


# Assigned by a method that is handed this object through its class.
class Settings:
    def apply(self):
        self.fetch = None


class Loader:
    def fetch(self, urls):
        return [u for u in urls]

    def load(self):
        Settings.apply(self)
        return self.fetch(None)  # not reported
