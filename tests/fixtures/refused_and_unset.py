"""Methods that raise for everyone who calls them, though nothing here does."""


class Row:
    @property
    def key(self):
        return 1

    def rekey(self):
        self.key = 2  # error: no setter


class Overridden:
    @property
    def key(self):
        return 1

    def rekey(self):
        self.key = 2


class Settable(Overridden):
    key = None


class Measured:
    @property
    def width(self):
        return 80

    def measure(self):
        if self.width is None:
            self.width = 2


class Cell:
    @property
    def place(self):
        return 1


def assign():
    cell = Cell()
    cell.place = 2  # error: no setter


def delete():
    cell = Cell()
    del cell.place  # error: no deleter


class Node:
    def render(self):
        raise NotImplementedError


class Load(Node):
    @staticmethod
    def resolve(field):
        field = field.model
        return field

    def rank(self):
        return self.term  # error: the program makes a `Load`, which is all there is of it


def load():
    return Load()


class Never(Node):
    def rank(self):
        return self.term_of_never


class Model:
    @classmethod
    def create(cls):
        made = cls()
        made.store()  # error: nothing sets `store`
        return made

    @classmethod
    def either(cls, other):
        made = cls()
        made = other
        return made.unknown


class Slotted:
    __slots__ = ("state",)

    def __init__(self, options):
        options.setdefault("narrow", 1)
        self.state = options

    def go(self):
        return self.narrow  # error: a string names it, but an object has no room for it


class Unslotted:
    def __init__(self, options):
        options.setdefault("wide", 1)
        self.__class__.names = options

    def go(self):
        return self.wide  # a warning: the string may be how it is given


class Window:
    def options(self, **overrides):
        if overrides.get("scope") == self.scope:  # error: `scope` is only a key
            del overrides["scope"]
        return overrides
