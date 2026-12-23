# An object has the attributes something set on it (3.3.2). One that `__init__` sets under another
# name than its methods read is not there, whatever the class inherits from the standard library,
# whatever other objects are asked about, and whatever text mentions its name.
#
# `__slots__` makes room for the names it lists and no others (3.3.2.4): reading one that nothing has
# set raises, and so does setting one that no class of the object lists, unless some class along the
# way has no `__slots__`, which gives its objects a `__dict__`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it. Python also
# has to raise wherever the checker reports an error.
import threading


def outcome(call):
    try:
        return call()
    except AttributeError:
        return "raised"


# Built on classes of the standard library, which give what they give and no more.
class Cached(property):
    def __init__(self, getter, fallback):
        super().__init__(getter)
        self.fallbak = fallback

    def __get__(self, instance, owner=None):
        return self.fallback


class Uses:
    cached = Cached(lambda self: 1, 2)


def reads_through_property():
    return Uses.cached


class Worker(threading.Thread):
    def __init__(self, job):
        super().__init__(name="worker")
        self.jbo = job

    def describe(self):
        return self.name

    def start_job(self):
        return self.job


def reads_on_a_thread():
    return Worker(1).start_job()


reveal_type(outcome(reads_through_property))  # expect: Literal["raised"]
reveal_type(outcome(reads_on_a_thread))  # expect: Literal["raised"]
reveal_type(Worker(1).describe() == "worker")  # expect: Literal[True]


# A class made by `type(...)` from one class says nothing of the others.
class Base:
    pass


Made = type("Made", (Base,), {"source": 1})


class Star:
    """Everything the source has."""

    def __init__(self, source):
        self.sorce = source

    def show(self):
        return self.source


def reads_beside_a_made_class():
    return Star(1).show()


reveal_type(outcome(reads_beside_a_made_class))  # expect: Literal["raised"]
reveal_type(Made().source)  # expect: Literal[1]


# Room is not a value.
class Pair:
    __slots__ = ("left", "right")

    def __init__(self, left):
        self.left = left

    def both(self):
        return (self.left, self.right)


def reads_an_empty_slot():
    return Pair(1).both()


reveal_type(outcome(reads_an_empty_slot))  # expect: Literal["raised"]


class Key:
    __slots__ = ("key",)

    def __init__(self, key):
        self.kye = key


def sets_what_is_not_listed():
    return Key(1)


reveal_type(outcome(sets_what_is_not_listed))  # expect: Literal["raised"]


# A property takes the write, and a class without `__slots__` makes room for anything.
class Through:
    __slots__ = ("_held",)

    @property
    def held(self):
        return self._held

    @held.setter
    def held(self, value):
        self._held = value

    def fill(self):
        self.held = 3
        return self.held


reveal_type(Through().fill())  # expect: Literal[3]


class Narrow:
    __slots__ = ()

    def put(self):
        self.anything = 4
        return self.anything


class Wide(Narrow):
    pass


reveal_type(Wide().put())  # expect: Literal[4]
