# Reading a callable's signature (Library Reference, `inspect.signature`,
# `inspect.getfullargspec`): its parameters are read from the function, or from the function a
# bound method holds, without calling it, and nothing is changed. What it gives holds the
# function's default values, which can be changed through it. A function with `__wrapped__`
# set (`functools.wraps`) is read through the one it wraps.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import functools
import inspect

calls = []


def record(path, size=3):
    calls.append(path)


inspect.signature(record)
reveal_type(len(calls))  # expect: Literal[0]
inspect.getfullargspec(record)
reveal_type(len(calls))  # expect: Literal[0]


class Tags(object):
    def __init__(self):
        self.seen = []

    def tag(self, name):
        self.seen.append(name)


tags = Tags()
inspect.signature(tags.tag)
reveal_type(len(tags.seen))  # expect: Literal[0]

# --- A default changed through what is read.


def collect(items=[]):
    return items


inspect.signature(collect).parameters["items"].default.append(1)
reveal_type(len(collect()))  # expect: Literal[1]

# --- A wrapper, read through what it wraps.


def wrapped(x):
    calls.append(x)


@functools.wraps(wrapped)
def wrapper(*args):
    return wrapped(*args)


inspect.signature(wrapper)
reveal_type(len(calls))  # expect: Literal[0]

# --- Registering a tag by its signature, as django's `Library.simple_tag` does.


class Library(object):
    def __init__(self):
        self.tags = {}

    def simple_tag(self, func):
        params = list(inspect.signature(func).parameters)
        self.tags[func.__name__] = (func, params)
        return func


register = Library()
registry_ready = []


@register.simple_tag
def static(path):
    registry_ready.append(path)
    return path


reveal_type(len(registry_ready))  # expect: Literal[0]
reveal_type(register.tags["static"][0] is static)  # expect: Literal[True]
