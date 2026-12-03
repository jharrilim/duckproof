# An attribute a method reads from `self` that no class the object may be of ever sets. A
# warning: code outside the project may still set it, on an object or in a subclass of its own.
from unseen import Base  # code the checker cannot see


class Shape:
    sides = 0

    def __init__(self, name):
        self.name = name

    def describe(self):
        return self.nmae                  # warning: misspelled

    def count(self):
        return self.sides

    def label(self):
        return self.title                 # set by a subclass: fine


class Square(Shape):
    def __init__(self, side):
        super().__init__("square")
        self.side = side
        self.title = "Square"

    def area(self):
        return self.sdie * self.side      # warning: misspelled


# Set some other way the checker can see.
class Settings:
    def __init__(self, **options):
        for key, value in options.items():
            setattr(self, key, value)     # by a name not written out: anything may be set

    def debug(self):
        return self.debug_level


class Point:
    __slots__ = ("x", "y")

    def __init__(self, x, y):
        self.x = x
        self.y = y

    def norm(self):
        return self.x + self.y + self.z   # warning: not a slot, and nothing sets it


class Lazy:
    def value(self):
        if not hasattr(self, "cached"):
            self.cached = 1
        return self.cached

    def guarded(self):
        try:
            return self.missing
        except AttributeError:
            return None


class Framework(Base):
    def run(self):
        return self.anything              # a base outside the project may set anything


# A class meant to be completed by another.
class SaveMixin:
    def save(self):
        return self.write()


class Exporter:
    def export(self):
        return self.render(self.data)

    def render(self, data):
        raise NotImplementedError


# A class that writes the method its base left for it is complete: what its own methods read
# must be set somewhere it can see. Found in peewee (`Node.__sql__`), bottle and Flask.
class HtmlExporter(Exporter):
    def __init__(self, data):
        self.data = data
        self.template = "<p>%s</p>"

    def render(self, data):
        return self.tempalte % data       # warning: misspelled


# Raising `NotImplementedError` in place of a method a base writes says it is not supported,
# not that a subclass is to write it.
class Writer:
    def write(self, text):
        return text


class ReadOnly(Writer):
    def __init__(self, content):
        self.content = content

    def write(self, text):
        raise NotImplementedError

    def read(self):
        return self.contnet               # warning: misspelled


# A subclass that leaves a method to be written: a subclass of its own may set what the class
# reads.
class Report:
    def show(self):
        return self.body


class PartialReport(Report):
    def heading(self):
        raise NotImplementedError


holder = Shape("x")
holder.extra = 1


class Extra:
    def read(self):
        return self.extra                 # some object is given `extra` from outside: fine
