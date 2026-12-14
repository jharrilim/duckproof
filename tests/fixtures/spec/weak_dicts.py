# Dicts of weak references (Library Reference, `weakref.WeakKeyDictionary` and
# `weakref.WeakValueDictionary`): looking a key up (`get`, `in`, `[]`) hashes the key and
# compares it with `==`, and keeps and calls nothing else. Where those are `object`'s and
# `type`'s, nothing of the program runs, and the key is as it was; where the key's class, or
# a class's metaclass, defines `__hash__`, that runs.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import weakref


class Model(object):
    def describe(self):
        return "model"


# --- A class looked up as a key: its methods are as they were.
cache = weakref.WeakKeyDictionary()
reveal_type(cache.get(Model))  # expect: None
reveal_type(Model in cache)  # expect: Literal[False]
reveal_type(Model().describe())  # expect: Literal["model"]
reveal_type(hasattr(Model.describe, "contribute_to_class"))  # expect: Literal[False]

# --- An object looked up: the same.
instance = Model()
instance.label = "first"
reveal_type(cache.get(instance, "missing"))  # expect: Literal["missing"]
reveal_type(instance.label)  # expect: Literal["first"]

# --- Keyed by name, values held weakly.
by_name = weakref.WeakValueDictionary()
reveal_type(by_name.get("model"))  # expect: None
reveal_type("model" in by_name)  # expect: Literal[False]


# --- A metaclass whose `__hash__` runs: what it does is done.
class Hashing(type):
    def __hash__(cls):
        cls.hashed = True
        return id(cls)


class Keyed(object, metaclass=Hashing):
    hashed = False


weakref.WeakKeyDictionary().get(Keyed)
reveal_type(Keyed.hashed)  # expect: Literal[True]


# --- An object whose class defines `__hash__`: the same.
class Counted(object):
    def __init__(self):
        self.hashes = 0

    def __hash__(self):
        self.hashes += 1
        return 1


counted = Counted()
weakref.WeakKeyDictionary().get(counted)
reveal_type(counted.hashes)  # expect: Literal[1]
