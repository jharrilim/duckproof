# An attribute an object has of its own only where one path was taken, read through the rules of
# attribute access (3.3.2): what the object holds comes before what its class answers with,
# unless the class holds a data descriptor, one with `__set__` or `__delete__` (3.3.2.3). Where
# the object holds nothing, the class answers as it does for any object: a descriptor's
# `__get__` is called, never the descriptor itself given, and `__getattr__` where the class has
# nothing under the name either. Which of the two is read depends on the path taken, so what
# `__get__` does is done on some paths only.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import json
import os

unsure = os.environ.get("NOT_SET_ANYWHERE")


class Log(object):
    ran = 0
    last = None


class Plain(object):
    """Keeps nothing on the object."""

    def __get__(self, instance, owner=None):
        if instance is None:
            return self
        Log.ran = 1
        Log.last = owner
        return 7


class Data(object):
    """Has `__set__` too, so it comes before what the object holds."""

    def __get__(self, instance, owner=None):
        return 7

    def __set__(self, instance, value):
        instance.__dict__["stored"] = value


class Cached(object):
    """Keeps what it works out on the object, as django's `cached_property` does."""

    def __init__(self, function):
        self.function = function
        self.name = function.__name__

    def __get__(self, instance, owner=None):
        if instance is None:
            return self
        result = instance.__dict__[self.name] = self.function(instance)
        return result


class Fails(object):
    def __get__(self, instance, owner=None):
        raise AttributeError("nothing here")


class Box(object):
    plain = Plain()
    data = Data()
    fails = Fails()
    value = "class"

    @Cached
    def size(self):
        return 7

    @Cached
    def made(self):
        return []

    def method(self):
        return "method"


class Answers(object):
    plain = Plain()
    fails = Fails()

    def __getattr__(self, name):
        Log.ran = 2
        return "asked " + name


# --- A descriptor with `__get__` alone.
Log.ran = 0
box = Box()
if unsure:
    box.plain = "own"
reveal_type(box.plain)  # expect: Literal["own"] | Literal[7]
reveal_type(Log.ran)  # expect: int

# The object holds the same value `__get__` would give: it runs on one path all the same.
Log.ran = 0
box = Box()
if unsure:
    box.plain = 7
reveal_type(box.plain)  # expect: Literal[7]
reveal_type(Log.ran)  # expect: int

# Held on every path, `__get__` does not run.
Log.ran = 0
box = Box()
if unsure:
    box.plain = "one"
else:
    box.plain = "other"
reveal_type(box.plain)  # expect: Literal["one"] | Literal["other"]
reveal_type(Log.ran)  # expect: Literal[0]

# Put in its `__dict__`, and by `setattr`.
box = Box()
if unsure:
    box.__dict__["plain"] = "own"
reveal_type(box.plain)  # expect: Literal["own"] | Literal[7]
box = Box()
if unsure:
    setattr(box, "plain", "own")
reveal_type(getattr(box, "plain"))  # expect: Literal["own"] | Literal[7]
reveal_type(getattr(box, "plain", None))  # expect: Literal["own"] | Literal[7]
reveal_type(hasattr(box, "plain"))  # expect: Literal[True]

# Taken away on one path: the class answers there.
box = Box()
box.plain = "own"
if unsure:
    del box.plain
reveal_type(box.plain)  # expect: Literal["own"] | Literal[7]


# --- One that keeps its answer on the object, read before on one path only.
box = Box()
if unsure:
    box.size
reveal_type(box.size)  # expect: Literal[7]
reveal_type(box.size)  # expect: Literal[7]

# Read again and again in a loop.
box = Box()
for _ in range(3):
    reveal_type(box.size)  # expect: Literal[7]
reveal_type(box.size)  # expect: Literal[7]
for _ in os.listdir("."):
    box.made.append(1)
reveal_type(box.made)  # expect: list[int]

# The object it gave is the one it goes on giving.
box = Box()
if unsure:
    box.made
first = box.made
reveal_type(first is box.made)  # expect: Literal[True]
first.append(1)
reveal_type(len(box.made))  # expect: Literal[1]


# --- A data descriptor comes first whatever the object holds.
box = Box()
if unsure:
    box.__dict__["data"] = "own"
reveal_type(box.data)  # expect: Literal[7]


# --- A `__get__` that raises `AttributeError`: the paths on which the object holds something
# are those that go on.
box = Box()
if not unsure:
    box.fails = "own"
reveal_type(box.fails)  # expect: Literal["own"]

answers = Answers()
if not unsure:
    answers.fails = "own"
reveal_type(answers.fails)  # expect: Literal["own"] | Literal["asked fails"]


# --- `__getattr__`, where neither the object nor the class has the name.
Log.ran = 0
answers = Answers()
if unsure:
    answers.other = "own"
reveal_type(answers.other)  # expect: Literal["own"] | Literal["asked other"]
reveal_type(Log.ran)  # expect: int
Log.ran = 0
answers = Answers()
if unsure:
    answers.plain = "own"
reveal_type(answers.plain)  # expect: Literal["own"] | Literal[7]
reveal_type(Log.ran)  # expect: int


# --- A plain value of the class, and a method.
box = Box()
if unsure:
    box.value = "own"
reveal_type(box.value)  # expect: Literal["own"] | Literal["class"]
box = Box()
if unsure:
    box.method = lambda: "own"
reveal_type(box.method())  # expect: Literal["own"] | Literal["method"]


# --- The name given to an accessor is read from a value cached this way, as django's
# `related_accessor_name` reads `related_model`.
class Relation(object):
    def __init__(self, model):
        self.to = model

    @Cached
    def model(self):
        return self.to

    def accessor(self):
        return self.model.__name__.lower() + "_set"


relation = Relation(Box)
for _ in os.listdir("."):
    reveal_type(relation.accessor())  # expect: Literal["box_set"]
setattr(Answers, relation.accessor(), 1)
reveal_type(Answers.box_set)  # expect: Literal[1]


# --- Set to something not known on one path: elsewhere it is not there, or the class answers.
Log.ran = 0
box = Box()
if unsure:
    box.plain = json.loads(unsure)
box.plain
reveal_type(Log.ran)  # expect: int


class Bare(object):
    pass


bare = Bare()
if unsure:
    bare.given = json.loads(unsure)
    Bare.shared = json.loads(unsure)
reveal_type(hasattr(bare, "given"))  # expect: bool
reveal_type(hasattr(bare, "shared"))  # expect: bool
reveal_type(hasattr(Bare, "shared"))  # expect: bool


# --- `hasattr` and `getattr` with a default read the attribute, so `__get__` runs.
Log.ran = 0
hasattr(Box(), "plain")
reveal_type(Log.ran)  # expect: Literal[1]
reveal_type(hasattr(Box(), "fails"))  # expect: Literal[False]
reveal_type(getattr(Box(), "fails", "default"))  # expect: Literal["default"]


# --- What the class holds may depend on the path too: each descriptor it may be is asked on the
# paths where it is the one.
class Nine(object):
    def __get__(self, instance, owner=None):
        Log.ran = 9
        return "nine"


class Either(object):
    made = Plain() if unsure else Nine()
    mixed = Plain() if unsure else "value"


either = Either()
Log.ran = 0
reveal_type(either.made)  # expect: Literal[7] | Literal["nine"]
reveal_type(Log.ran)  # expect: int
reveal_type(either.mixed)  # expect: Literal[7] | Literal["value"]
reveal_type(Nine.__get__(either.made, None))  # expect: Literal["nine"]


class Given(object):
    pass


if not unsure:
    Given.made = Nine()
given = Given()
reveal_type(given.made)  # expect: Literal["nine"]
reveal_type(Given.made)  # expect: Literal["nine"]


# --- The same for an assignment, which a descriptor with `__set__` takes (3.3.2.2).
class Doubles(object):
    def __get__(self, instance, owner=None):
        return instance.__dict__["kept"]

    def __set__(self, instance, value):
        instance.__dict__["kept"] = value * 2


class Triples(Doubles):
    def __set__(self, instance, value):
        instance.__dict__["kept"] = value * 3


class Sets(object):
    number = Doubles() if unsure else Triples()


sets = Sets()
sets.number = "ab"
reveal_type(sets.number)  # expect: Literal["ababab"] | Literal["abab"]
if not unsure:
    Given.number = Doubles()
given.number = "ab"
reveal_type(given.number)  # expect: Literal["abab"] | Literal["ab"]
