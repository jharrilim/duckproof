# An object's namespace (data model, `object.__dict__`): assigning `obj.__dict__ = d` makes the
# dict `d` itself the object's namespace, not a copy of it. What is set on the object is then
# in `d`, and what is put in `d` is on the object. Only a dict can be assigned (`TypeError`), and
# the namespace cannot be deleted (`TypeError`).
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


class Empty(object):
    pass


class Field(object):
    def __init__(self, name):
        self.name = name


# The dict itself, both ways.
values = {"x": 1}
shared = Empty()
shared.__dict__ = values
reveal_type(shared.x)  # expect: Literal[1]
shared.y = 2
reveal_type(values["y"])  # expect: Literal[2]
reveal_type(len(values))  # expect: Literal[2]
values["z"] = 3
reveal_type(shared.z)  # expect: Literal[3]
reveal_type(shared.__dict__ is values)  # expect: Literal[True]

# What the object held before is gone with its old namespace.
replaced = Field("old")
replaced.__dict__ = {"other": True}
reveal_type(hasattr(replaced, "name"))  # expect: Literal[False]
reveal_type(replaced.other)  # expect: Literal[True]

# A copy of another object's namespace, as django's `Field.__copy__` and peewee's `clone` make:
# the two hold the same values, and are not one.
original = Field("title")
copied = Empty()
copied.__dict__ = original.__dict__.copy()
reveal_type(copied.name)  # expect: Literal["title"]
copied.name = "renamed"
reveal_type(original.name)  # expect: Literal["title"]
also = Empty()
also.__dict__ = dict(original.__dict__)
reveal_type(also.name)  # expect: Literal["title"]

# Another object's namespace itself: the two objects share it.
twin = Empty()
twin.__dict__ = original.__dict__
twin.name = "both"
reveal_type(original.name)  # expect: Literal["both"]

# Not a dict: `TypeError`, and the namespace is as it was.
kept = Field("kept")
try:
    kept.__dict__ = ["name"]
    assigned = True
except TypeError:
    assigned = False
reveal_type(assigned)  # expect: Literal[False]
reveal_type(kept.name)  # expect: Literal["kept"]


# A class whose objects have no namespace: `AttributeError`.
class Slotted(object):
    __slots__ = ("name",)


try:
    Slotted().__dict__ = {}
    slotted = True
except AttributeError:
    slotted = False
reveal_type(slotted)  # expect: Literal[False]
