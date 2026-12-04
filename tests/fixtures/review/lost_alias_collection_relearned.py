# A list, set or dict that is also held by something the checker lost track of is given
# unknown contents at that moment, but emptying it (clear(), `*= 0`, `if not x:`) makes its
# contents exactly known again, and later changes through the lost alias are not seen.
import typing


class Plain:
    pass


class Named:
    name = "n"


def names(items):
    return [it.name for it in items]


class Holder:
    def __init__(self, items):
        self.items = items


b1 = [0]
x1 = typing.cast(list, b1)     # x1 is b1; the checker has x1 as Unknown
b1.clear()
b1.append(1)
x1.append("s")
reveal_type(b1)                # duckproof: list[Literal[1]]   python: [1, 's']

b2 = [0]
x2 = y2 = b2                   # chained assignment: modelled now, so x2 is b2
b2 *= 0
b2.append(1)
x2.append("s")
reveal_type(b2)                # duckproof: list[Literal[1] | Literal["s"]]   python: [1, 's']

b3 = {"k": 0}
h3 = Holder(b3)
str.format("{}", h3)           # h3 handed to code that is not followed
b3.clear()
b3["a"] = 1
h3.items["b"] = "s"
reveal_type(b3)                # duckproof: dict[Literal["a"], Literal[1]]   python: {'a': 1, 'b': 's'}

b4 = []
x4 = typing.cast(list, b4)
if not b4:
    b4.append(1)
    x4.append("s")
    reveal_type(b4)            # duckproof: list[Literal[1]]   python: [1, 's']

b5 = [0]
x5 = typing.cast(list, b5)
b5.clear()
b5.append(Plain())
x5.clear()
x5.append(Named())
names(b5)                      # duckproof: error duck-constraint (elements: missing `name`)   python: fine
