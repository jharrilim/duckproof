# `//`, `**`, `&`, `^`, `<<`, `>>` and `@`, and unary `+` and `~`, as Python computes them on
# numbers written out: floor division rounds down, `**` with a negative exponent is a float,
# `bool` is an `int` (but two bools under `&`, `|`, `^` stay a `bool`). On sets, `&`, `^` and
# `-` keep what the elements may be. On an object of the project, the class's method runs
# (`__floordiv__`, `__rpow__`, `__invert__` and the rest). `//=`, `**=`, `<<=`, `>>=` rebind.
# What Python refuses (a float's bits, `@` on numbers, `~` on a float) is an error. Before,
# each of these was `Unknown`, as was a `bytes` literal, which is now a `bytes`.
import os

reveal_type(7 // 2)
reveal_type(-7 // 2)
reveal_type(7.5 // 2)
reveal_type(2 ** 10)
reveal_type(2 ** -1)
reveal_type(6 & 3)
reveal_type(6 ^ 3)
reveal_type(1 << 4)
reveal_type(-16 >> 2)
reveal_type(~5)
reveal_type(+5)
reveal_type(-True)
reveal_type(True + True)
reveal_type(True & False)
reveal_type({1, 2} & {2})
reveal_type({1} ^ {"a"})
reveal_type({1, 2} - {2})

count = 10
count //= 3
count **= 2
count <<= 1
reveal_type(count)

exponent = 2 if os.environ.get("SQUARE") else -1
reveal_type(3 ** exponent)


class Vector(object):
    def __init__(self, x):
        self.x = x

    def __floordiv__(self, other):
        return Vector(self.x // other)

    def __rpow__(self, base):
        return base ** self.x

    def __invert__(self):
        return Vector(-self.x)


reveal_type((Vector(9) // 2).x)
reveal_type(2 ** Vector(3))
reveal_type((~Vector(4)).x)

data = b"abc"
reveal_type(data)
reveal_type(data.decode())


def shifted():
    return 2 << 1.5  # error: a float has no bits to shift


def inverted():
    return ~1.5  # error: bad operand type for unary ~
