"""Truth value testing (Library Reference, "Truth Value Testing"; 3.3.1, `object.__bool__`): an object
is true unless its class defines `__bool__` or, without that, `__len__`, which then say.

Each `# expect:` is what Python determines at that point; the conformance test has Python confirm it.
"""

import enum


class Plain:
    pass


class Inherits(Plain):
    def __init__(self, value):
        self.value = value


class Answers:
    """Answers for any attribute read, which the language does not ask for `__bool__` (3.3.12)."""

    def __getattr__(self, name):
        return lambda: False


class Compared:
    """What `==` gives has no part in it."""

    def __eq__(self, other):
        return False


class Bool:
    def __init__(self, truth):
        self.truth = truth

    def __bool__(self):
        return self.truth


class Sized:
    def __init__(self, items):
        self.items = items

    def __len__(self):
        return len(self.items)


class Both(Sized):
    def __bool__(self):
        return True


class Listed(list):
    pass


class Number(int):
    pass


class Color(enum.Enum):
    RED = 0


class Level(enum.IntEnum):
    NONE = 0


reveal_type(bool(Plain()))  # expect: Literal[True]
reveal_type(bool(Inherits(0)))  # expect: Literal[True]
reveal_type(not Inherits(0))  # expect: Literal[False]
reveal_type(bool(Answers()))  # expect: Literal[True]
reveal_type(bool(Compared()))  # expect: Literal[True]
reveal_type(bool(Bool(False)))  # expect: Literal[False]
reveal_type(bool(Bool(True)))  # expect: Literal[True]
reveal_type(bool(Sized([])))  # expect: Literal[False]
reveal_type(bool(Sized([0])))  # expect: Literal[True]
reveal_type(bool(Both([])))  # expect: Literal[True]
reveal_type(bool(Listed()))  # expect: Literal[False]
reveal_type(bool(Listed([1])))  # expect: Literal[True]
reveal_type(bool(Number(0)))  # expect: Literal[False]
reveal_type(bool(Color.RED))  # expect: Literal[True]
reveal_type(bool(Level.NONE))  # expect: Literal[False]
reveal_type(bool(object()))  # expect: Literal[True]

# An attribute of the object itself is not asked: the class is.
own = Plain()
own.__bool__ = lambda: False
reveal_type(bool(own))  # expect: Literal[True]


# --- Where a test decides what runs.
def described(thing):
    parts = []
    if thing:
        parts.append(1)
    if thing and thing.value:
        parts.append("two")
    return parts


reveal_type(len(described(Inherits(3))))  # expect: Literal[2]
reveal_type(described(Inherits(3))[1])  # expect: Literal["two"]
reveal_type(len(described(Inherits(0))))  # expect: Literal[1]
reveal_type((Inherits(5) or None).value)  # expect: Literal[5]


# --- Given to the class later.
class Later:
    pass


later = Later()
Later.__len__ = lambda self: 0
reveal_type(bool(later))  # expect: Literal[False]


# --- A method of a class others inherit from.
class Tree:
    def first(self):
        if self:
            return "some"
        return "none"


class Empty(Tree):
    def __len__(self):
        return 0


reveal_type(Tree().first())  # expect: Literal["some"]
reveal_type(Empty().first())  # expect: Literal["none"]


# --- One of several.
def either(flag):
    found = Plain() if flag else None
    if not found:
        reveal_type(found)  # expect: None
    return found


either(False)
