# Changing an object's class (data model: an object's type can change "under certain controlled
# conditions"; the setter is `object.__class__`): `obj.__class__ = C` is allowed where `C` is a
# class whose objects are laid out as `obj`'s are, as two classes of the project built on
# `object` without `__slots__` are. The object keeps what it holds, and its attributes are then
# looked up through `C`. A value that is not a class, or a class laid out otherwise (with
# `__slots__`, or a builtin one), raises `TypeError` and changes nothing.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


class Empty(object):
    pass


class Field(object):
    kind = "field"

    def __init__(self, name):
        self.name = name

    def describe(self):
        return "field " + self.name


# An object of no class's own, made one of another, as django's `Field.__copy__` makes it.
made = Empty()
made.name = "title"
made.__class__ = Field
reveal_type(made.describe())  # expect: Literal["field title"]
reveal_type(made.kind)  # expect: Literal["field"]
reveal_type(type(made) is Field)  # expect: Literal[True]
reveal_type(isinstance(made, Field))  # expect: Literal[True]
reveal_type(isinstance(made, Empty))  # expect: Literal[False]
reveal_type(made.name)  # expect: Literal["title"]

# The class read from another object, as `self.__class__` is.
original = Field("other")
twin = Empty()
twin.__class__ = original.__class__
reveal_type(type(twin) is Field)  # expect: Literal[True]
reveal_type(hasattr(twin, "name"))  # expect: Literal[False]


# A subclass, and back.
class Special(Field):
    kind = "special"


switched = Field("switched")
switched.__class__ = Special
reveal_type(switched.kind)  # expect: Literal["special"]
switched.__class__ = Field
reveal_type(switched.kind)  # expect: Literal["field"]


# Laid out otherwise: `TypeError`, and the object is as it was.
class Slotted(object):
    __slots__ = ("name",)


kept = Field("kept")
try:
    kept.__class__ = Slotted
    changed = True
except TypeError:
    changed = False
reveal_type(changed)  # expect: Literal[False]
reveal_type(type(kept) is Field)  # expect: Literal[True]

try:
    kept.__class__ = int
    to_int = True
except TypeError:
    to_int = False
reveal_type(to_int)  # expect: Literal[False]

try:
    kept.__class__ = "Field"
    to_string = True
except TypeError:
    to_string = False
reveal_type(to_string)  # expect: Literal[False]

# Held by another object too: every reference to it sees the new class.
held = Empty()
held.name = "held"
holders = [held]
held.__class__ = Field
reveal_type(holders[0].describe())  # expect: Literal["field held"]
reveal_type(type(holders[0]) is Field)  # expect: Literal[True]
