# A call of a standard library class is checked against the stub's `__new__` or `__init__`
# (tycheck/src/stubs.rs `constructor`), but calling `enum.Enum` and its subclasses goes
# through `EnumMeta.__call__`, which also takes the functional API
# `Enum(name, members)`. The stub's `Enum.__new__(cls, value)` takes one argument.
#
# was: warning[type::arity] at lines 11 and 12 ("`enum.Enum` cannot be called this
#          way: it takes at most 1 positional argument(s), but 2 were given").
# Python:  prints "Color.RED 2".
import enum

Color = enum.Enum("Color", "RED GREEN")
Num = enum.IntEnum("Num", ["ONE", "TWO"])
print(Color.RED, Num.TWO)
