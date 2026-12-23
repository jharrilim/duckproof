# `len(x)` and `x[k]` (6.3.2; data model 3.3.7) ask the type of `x` for `__len__` and
# `__getitem__`, looked up on the type, not the object (3.3.12). A number, `bool`, `None`, a
# function and an iterator (a generator, `map`, `filter`, `zip`) have neither, a set has no
# `__getitem__`, and an object of a class that defines neither has neither: Python raises
# `TypeError`. A class is subscripted through `__class_getitem__` (`list[int]`).
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


class Plain:
    pass


class Sized:
    def __len__(self):
        return 3

    def __getitem__(self, index):
        return index * 2


def length(value):
    try:
        return len(value)
    except TypeError:
        return "no length"


def first(value):
    try:
        return value[0]
    except TypeError:
        return "not subscriptable"


reveal_type(length(5))  # expect: Literal["no length"]
reveal_type(length(None))  # expect: Literal["no length"]
reveal_type(length(n for n in range(3)))  # expect: Literal["no length"]
reveal_type(length(Plain()))  # expect: Literal["no length"]
reveal_type(length(Sized()))  # expect: Literal[3]
reveal_type(length({1, 2}))  # expect: Literal[2]
reveal_type(first(map(int, "12")))  # expect: Literal["not subscriptable"]
reveal_type(first({1, 2}))  # expect: Literal["not subscriptable"]
reveal_type(first(Plain()))  # expect: Literal["not subscriptable"]
reveal_type(first(Sized()))  # expect: Literal[0]
reveal_type(first("ab"))  # expect: Literal["a"]
reveal_type(hasattr(Plain(), "__getitem__"))  # expect: Literal[False]

# What a program asks before indexing or measuring (`hasattr`, `isinstance` against the abstract
# classes of `collections.abc`) is answered by the same lookup on the type.
from collections.abc import Container, Sequence, Sized

squares = (n * n for n in range(3))
reveal_type(hasattr(squares, "__len__"))  # expect: Literal[False]
reveal_type(hasattr([], "__len__"))  # expect: Literal[True]
reveal_type(hasattr(5, "__getitem__"))  # expect: Literal[False]
reveal_type(isinstance(squares, Sequence))  # expect: Literal[False]
reveal_type(isinstance(squares, Sized))  # expect: Literal[False]
reveal_type(isinstance(squares, Container))  # expect: Literal[False]
reveal_type(isinstance(iter("ab"), (tuple, list)))  # expect: Literal[False]
reveal_type(isinstance("ab", Sequence))  # expect: Literal[True]
