# Value comparisons, as the Python language reference defines them (6.10.1): `x == y` asks
# `x.__eq__(y)`, then the reflected `y.__eq__(x)`; where neither answers, it is identity, `x is
# y`. `!=` asks `__ne__`, which by default inverts `__eq__`. A class compares as its metaclass
# says (3.3.3.3): `type` defines no comparison of its own, so two classes are equal only when
# they are the same class, unless a metaclass defines `__eq__`. Builtin values compare by value,
# and never equal an object whose class does not say so.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from unseen import unknown_flag


# --- Objects of a class with no `__eq__`: identity.
class Box(object):
    pass


box = Box()
other = Box()
reveal_type(box == other)  # expect: Literal[False]
reveal_type(box == box)  # expect: Literal[True]
reveal_type(box != other)  # expect: Literal[True]
reveal_type(box != box)  # expect: Literal[False]
reveal_type(box == 1)  # expect: Literal[False]
reveal_type("box" != box)  # expect: Literal[True]
reveal_type(box == None)  # expect: Literal[False]


# --- A class whose `__eq__` answers, either way round.
class AlwaysEqual(object):
    def __eq__(self, other):
        return True


reveal_type(AlwaysEqual() == box)  # expect: Literal[True]
reveal_type(box == AlwaysEqual())  # expect: Literal[True]
reveal_type(box != AlwaysEqual())  # expect: Literal[False]


# --- Classes made by `type`: equal only to themselves.
class Other(object):
    pass


reveal_type(Box == Other)  # expect: Literal[False]
reveal_type(Box == Box)  # expect: Literal[True]
reveal_type(Box != Other)  # expect: Literal[True]
reveal_type(Box == AlwaysEqual)  # expect: Literal[False]
reveal_type(Box == 1)  # expect: Literal[False]
reveal_type("Box" == Box)  # expect: Literal[False]
reveal_type(Box == box)  # expect: Literal[False]
reveal_type(box == Box)  # expect: Literal[False]
reveal_type(Box == int)  # expect: Literal[False]


# --- Classes made by a metaclass of the project with no `__eq__`: the same.
class Meta(type):
    def __new__(mcs, name, bases, namespace):
        return super(Meta, mcs).__new__(mcs, name, bases, namespace)


class Model(metaclass=Meta):
    pass


class Article(Model):
    pass


class Comment(Model):
    pass


reveal_type(Article == Model)  # expect: Literal[False]
reveal_type(Article == Article)  # expect: Literal[True]
reveal_type(Article != Comment)  # expect: Literal[True]
reveal_type(Article == Box)  # expect: Literal[False]
reveal_type(Box == Article)  # expect: Literal[False]
reveal_type(Article == "Article")  # expect: Literal[False]


# --- A metaclass whose `__eq__` answers: what it says.
class EqualMeta(type):
    def __eq__(cls, other):
        return isinstance(other, EqualMeta)

    __hash__ = type.__hash__


class Equal(metaclass=EqualMeta):
    pass


class Same(metaclass=EqualMeta):
    pass


reveal_type(Equal == Same)  # expect: Literal[True]
reveal_type(Equal != Same)  # expect: Literal[False]
reveal_type(Equal == Box)  # expect: Literal[False]


# --- One of several: known when each gives the same answer.
either = Article if unknown_flag else Comment
reveal_type(either == Model)  # expect: Literal[False]
reveal_type(either == Article)  # expect: bool
reveal_type(either != Box)  # expect: Literal[True]

# --- Numbers compare by value across `int`, `float` and `bool`, exactly.
reveal_type(1 == 1.0)  # expect: Literal[True]
reveal_type(True == 1)  # expect: Literal[True]
reveal_type(0.5 == 0)  # expect: Literal[False]
reveal_type(9007199254740993 == 9007199254740992.0)  # expect: Literal[False]
reveal_type(9007199254740993 in (9007199254740992.0,))  # expect: Literal[False]
reveal_type(9007199254740992 in (9007199254740992.0,))  # expect: Literal[True]

# --- Mappings are equal when they hold the same keys with equal values under each; sets when
# each holds what the other does (6.10.1). An empty one known to be so is equal to another.
empty = {}
reveal_type(empty == {})  # expect: Literal[True]
reveal_type({} != {})  # expect: Literal[False]
settings = {"ENGINE": "dummy", "OPTIONS": {}}
reveal_type(settings == {"ENGINE": "dummy", "OPTIONS": {}})  # expect: Literal[True]
reveal_type(settings == {"ENGINE": "dummy"})  # expect: Literal[False]
reveal_type(settings == {"ENGINE": "other", "OPTIONS": {}})  # expect: Literal[False]
reveal_type(settings == {"OPTIONS": {}, "ENGINE": "dummy"})  # expect: Literal[True]
reveal_type(settings == {"ENGINE": "dummy", "OPTIONS": {"a": 1}})  # expect: Literal[False]
reveal_type(settings == {})  # expect: Literal[False]
reveal_type({1: "a"} == {1.0: "a"})  # expect: bool
reveal_type(set() == set())  # expect: Literal[True]
reveal_type(empty == set())  # expect: Literal[False]
maybe = {"a": 1}
if unknown_flag:
    maybe["b"] = 2
reveal_type(maybe == {"a": 1})  # expect: bool
reveal_type(maybe == {"c": 1})  # expect: Literal[False]

# --- A dict compared with an empty one decides which way a branch goes.
databases = {}
if databases == {}:
    databases = {"default": {"ENGINE": "dummy"}}
reveal_type(databases["default"]["ENGINE"])  # expect: Literal["dummy"]
