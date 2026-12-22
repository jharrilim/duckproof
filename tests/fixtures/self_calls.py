# Calls a method makes through `self` are checked against the class's own method.
class Report:
    def __init__(self, title):
        self.title = title

    def heading(self, level):
        return "#" * level + " " + self.title

    def render(self):
        # Too few, too many, and a keyword the method does not take.
        self.heading()
        self.heading(1, 2)
        self.heading(depth=1)
        return self.heading(1)

    def footer(self, text, *, upper=False):
        return text.upper() if upper else text

    def close(self):
        return self.footer("end", upper=True)


Report("a").render()


# The method may be a subclass's. It is an error only if no method the project has under
# the name takes the call.
class Base:
    def run(self):
        return self.step(1, 2)

    def step(self):
        raise NotImplementedError("subclasses provide step")

    def load(self):
        return self.parse("x", "y")

    def parse(self, text):
        return text


class Child(Base):
    def step(self, a, b):
        return a + b

    def parse(self, text, encoding):
        return text + encoding


reveal_type(Child().run())
reveal_type(Child().load())


# Neither the class's own method nor the subclass's takes it.
class Shape:
    def area(self):
        return self.scale(1, 2, 3)

    def scale(self, factor):
        return factor


class Square(Shape):
    def scale(self, factor, origin):
        return factor


# A method the class does not define is left alone: a subclass, or the object, may have it.
class Mixin:
    def save(self):
        return self.write(1, 2, 3)


# Something that is not a plain method says nothing about how it is called.
class Wrapped:
    @staticmethod
    def helper(a):
        return a

    @classmethod
    def make(cls, a):
        return cls.helper(a)

    def use(self):
        return self.helper(1)


# What the method requires of an argument is checked too, where the argument is known.
class Loader:
    def read(self, source):
        return source.lines

    def total(self, items):
        count = 0
        for item in items:
            count += 1
        return count

    def run(self, source):
        self.read(None)
        self.total(5)
        self.total([1, 2])
        # A parameter of this method is not known to be anything.
        return self.read(source)


# Suited to a subclass's method, if not to the class's own.
class Reader:
    def get(self, key):
        return key.name

    def first(self):
        return self.get(0)


class IndexReader(Reader):
    def get(self, key):
        return key + 1


# A method whose body only stands in for a subclass's (a docstring, `...`, `pass`, a `raise`)
# may be replaced by what a subclass gives; one whose body calls something does work of its
# own, docstring or not, and a call it does not take is wrong.
class Output:
    def __init__(self):
        self.buffer = []

    def write_raw(self, data):
        """Write raw data to the output."""
        self.buffer.append(data)

    def flush(self):
        """Flush the output."""
        ...

    def erase_screen(self):
        self.write_raw("\x1b[2J", "extra")
        self.flush("now")
