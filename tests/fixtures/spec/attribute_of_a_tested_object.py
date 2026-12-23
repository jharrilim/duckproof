# `isinstance(obj, C)` answers from the class of the object (built-in functions): on the path where it
# is true, the object is one of `C`, whatever else is known of it, and has what such objects have
# (3.3.2). So is one the program made and handed to code that cannot be followed: it is still of its
# class. An attribute nothing sets on them is not there to be read.
#
# An annotation (3.10, PEP 484) says less: Python does not check it. Only an attribute that nothing at
# all has is known to be missing from an object declared to be of a class.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. Python also
# has to raise wherever the checker reports an error.
import inspect


def outcome(call, *args):
    try:
        return call(*args)
    except AttributeError:
        return "raised"


class Curried:
    def __init__(self, func):
        self.func = func

    # The class is not bound yet where its methods are defined, but is once they run.
    def same(self, other):
        if not isinstance(other, Curried):
            return False
        return other.function is self.func


class Named(Curried):
    def __init__(self, func, name):
        super().__init__(func)
        self.name = name


# A subclass may have more than the class asked about.
def name_of(value):
    if isinstance(value, Curried):
        return value.name
    return None


def decoded(value):
    if isinstance(value, bytes):
        return value.decodee("utf8")
    return value


# Every object of a class of the standard library, declared to be one by a stub.
def kinds(function):
    return [parameter.kindd for parameter in inspect.signature(function).parameters.values()]


# What the test found is said of the object, not of the name: this one holds another by then.
def rebound(value):
    if isinstance(value, Curried):
        value = Holder()
    return value.held


class Holder:
    held = 1


# Asked whether it has it first.
def asked(value):
    if isinstance(value, Curried) and hasattr(value, "extra"):
        return value.extra
    return None


class Page:
    kind = "page"

    def __init__(self):
        self.text = ""


class Index:
    kind = "index"

    def __init__(self):
        self.entries = {}


# Told apart by what they hold: the read is only reached for an `Index`.
def entries(node):
    if node.kind == "index":
        return node.entries
    return {}


# Printed: `print` may do anything to it, but it is a `Page` all the same.
def printed():
    page = Page()
    print(page, end="", file=None)
    return page.textt


# Read through the class, a descriptor's `__get__` answers (3.3.2.2): what is read is what it gives,
# a string here, and not the descriptor.
class Documented(property):
    def __init__(self, getter, of_class):
        super().__init__(getter)
        self.of_class = of_class

    def __get__(self, instance, owner=None):
        if instance is None:
            return self.of_class
        return super().__get__(instance, owner)


class Described:
    """What it is"""

    __doc__ = Documented(lambda self: "one", __doc__)


def words():
    return Described.__doc__.split()


same = outcome(Curried(len).same, Curried(len))
reveal_type(same)  # expect: Literal["raised"]

named = outcome(name_of, Named(len, "n"))
reveal_type(named)  # expect: Literal["n"]

text = outcome(decoded, b"a")
reveal_type(text)  # expect: Literal["raised"]

found = outcome(kinds, outcome)
reveal_type(found)  # expect: Literal["raised"]

other = outcome(rebound, Curried(len))
reveal_type(other)  # expect: Literal[1]

nothing = outcome(asked, Curried(len))
reveal_type(nothing)  # expect: None

listed = outcome(entries, Index())
reveal_type(listed)  # expect: dict

seen = outcome(printed)
reveal_type(seen)  # expect: Literal["raised"]

answered = outcome(words)
reveal_type(answered)  # expect: list
