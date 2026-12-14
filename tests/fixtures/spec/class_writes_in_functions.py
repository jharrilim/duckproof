# Writes on a class from a function body, as the Python language reference defines them: a
# function definition binds the function and does not run its body (8.7); an assignment to an
# attribute of a class sets it in the class's namespace (3.3.2) when the assignment runs. A
# class that only an uncalled function writes holds what its body gave it; once the function
# is called, it holds what the function set.
#
# Each `# expect:` is what Python determines at that point, written as the checker writes
# types: the conformance test (tests/spec.rs) compares the checker's answer with it, and has
# Python confirm it.


class Config(object):
    registry = "default"
    count = 5

    @classmethod
    def reset(cls):
        cls.count = 0


def enable():
    Config.registry = "test"


def disable():
    setattr(Config, "registry", "off")


def add_extra():
    Config.extra = 1


# None of them has run.
reveal_type(Config.registry)  # expect: Literal["default"]
reveal_type(Config.count)  # expect: Literal[5]
reveal_type(hasattr(Config, "extra"))  # expect: Literal[False]

# Called, each sets what it sets, from then on.
enable()
reveal_type(Config.registry)  # expect: Literal["test"]
disable()
reveal_type(Config.registry)  # expect: Literal["off"]
Config.reset()
reveal_type(Config.count)  # expect: Literal[0]
add_extra()
reveal_type(Config.extra)  # expect: Literal[1]


# A method that writes its own class: when an object is made, and when one of its methods is
# called.
class Counter(object):
    made = 0

    def __init__(self):
        type(self).made = 1

    def bump(self):
        Counter.made = Counter.made + 1


reveal_type(Counter.made)  # expect: Literal[0]
counter = Counter()
reveal_type(Counter.made)  # expect: Literal[1]
counter.bump()
reveal_type(Counter.made)  # expect: Literal[2]


# A function that reads the class, called where nothing has written it.
class Settings(object):
    mode = "safe"


def configure():
    Settings.mode = "fast"


def current_mode():
    return Settings.mode


reveal_type(current_mode())  # expect: Literal["safe"]
configure()
reveal_type(current_mode())  # expect: Literal["fast"]


# --- A method that writes its own class by the class's name: the name is looked up when the
# method runs (4.2.2), not where it is defined, before the class statement has bound it.
# Handed to code that is not followed (`heapq` compares with `<`), the method may have run.
import heapq


class Counted(object):
    compared = 0

    def __init__(self, order):
        self.order = order

    def __lt__(self, other):
        Counted.compared += 1
        return self.order < other.order


reveal_type(Counted.compared)  # expect: Literal[0]
queue = [Counted(1)]
heapq.heappush(queue, Counted(0))
reveal_type(Counted.compared)  # expect: Literal[1]


# --- Whether a class has a name, when a function body assigns that name through a parameter:
# the body assigns nothing until the function runs (8.7), and then only on what it is given.
# The class it is never given lacks the name. A function handed to code that is not followed
# may be run on anything that code holds, and an object not known may be any class: then
# whether a class has the name is not known.
import json


class Registered(object):
    pass


class NeverRegistered(object):
    pass


def register(cls):
    cls.registry_key = "key"


def unregister(cls):
    del cls.registry_key


reveal_type(hasattr(Registered, "registry_key"))  # expect: Literal[False]
reveal_type(hasattr(NeverRegistered, "registry_key"))  # expect: Literal[False]
register(Registered)
reveal_type(hasattr(Registered, "registry_key"))  # expect: Literal[True]
reveal_type(hasattr(NeverRegistered, "registry_key"))  # expect: Literal[False]
unregister(Registered)
reveal_type(hasattr(Registered, "registry_key"))  # expect: Literal[False]
reveal_type(hasattr(NeverRegistered, "registry_key"))  # expect: Literal[False]


def tag_later(cls):
    cls.tagged_later = True
    return str(cls)


reveal_type(hasattr(NeverRegistered, "tagged_later"))  # expect: Literal[False]
json.dumps([], default=tag_later)
reveal_type(hasattr(NeverRegistered, "tagged_later"))  # expect: Literal[False]

decoded = json.loads("{}")
try:
    decoded.marked_by_decoder = True
except AttributeError:
    pass
reveal_type(hasattr(NeverRegistered, "marked_by_decoder"))  # expect: Literal[False]

# --- A function not followed that writes a class adds that one name to it (3.3.2): the class
# may have it, or not, and every other name it has, and the objects made from it, are as
# they were. Here `remember` is handed to `json.dumps` as `default`, which may call it with
# anything it cannot encode. `field`, made before and not handed on, is as it was.


class Lookups(object):
    kind = "char"

    def __init__(self):
        self.max_length = 10

    def describe(self):
        return "field"


def remember(value):
    Lookups.class_lookups = {}
    return str(value)


field = Lookups()
json.dumps([object()], default=remember)
reveal_type(Lookups.kind)  # expect: Literal["char"]
reveal_type(Lookups().describe())  # expect: Literal["field"]
reveal_type(hasattr(Lookups, "other_name"))  # expect: Literal[False]
reveal_type(hasattr(Lookups, "class_lookups"))  # expect: Literal[True]
reveal_type(hasattr(field, "contribute_to_class"))  # expect: Literal[False]
reveal_type(field.max_length)  # expect: Literal[10]
reveal_type(Lookups.class_lookups)  # expect: dict[Never, Never]

# --- A function never called runs nothing (8.7): not the metaclass its body would call, and
# so not what that metaclass's `__new__` assigns, as `six.with_metaclass`'s `__new__` calls
# `meta(name, bases, d)`. Called, it runs: what it assigns is on the class it makes.


class Flagging(type):
    def __new__(mcs, name, bases, namespace):
        new_class = super(Flagging, mcs).__new__(mcs, name, bases, namespace)
        new_class.flagged_by_meta = True
        return new_class


class Unflagged(object):
    pass


def make_flagged(name):
    return Flagging(name, (), {})


reveal_type(hasattr(Unflagged, "flagged_by_meta"))  # expect: Literal[False]
Made = make_flagged("Made")
reveal_type(hasattr(Unflagged, "flagged_by_meta"))  # expect: Literal[False]
reveal_type(hasattr(Made, "flagged_by_meta"))  # expect: Literal[True]
