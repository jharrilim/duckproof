# A class attribute of a class with an external base (or metaclass) is read as its plain value.
import enum
import typing


class Color(enum.Enum):
    R = 1


class P(typing.NamedTuple):
    x: int = 0


reveal_type(Color.R)        # duckproof: Literal[1]      python: <Color.R: 1>
reveal_type(Color.R == 1)   # not known: the enum may compare as it likes (python: False)
r = "no"
if Color.R == 1:
    r = 5
reveal_type(r)              # duckproof: Literal[5]      python: 'no'
reveal_type(P(5).x)         # duckproof: Literal[0]      python: 5
