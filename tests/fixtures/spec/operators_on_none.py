# Binary arithmetic operations (6.6-6.9, data model 3.3.8): `x op y` asks `x`'s method, then
# `y`'s reflected one. `NoneType` defines none, and those of the builtin values (numbers, strings,
# tuples, lists, sets, dicts) return `NotImplemented` for `None`, so with `None` on either side
# Python raises `TypeError`. Not `str % None`, which formats it, nor `None | int`, where the
# class's `type.__ror__` makes a union.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
TIMEOUT = None


def scaled(factor):
    try:
        return TIMEOUT * factor
    except TypeError:
        return "refused"


def added(value):
    try:
        return value + None
    except TypeError:
        return "refused"


def joined(items):
    try:
        return items + None
    except TypeError:
        return "refused"


def formatted():
    return "%s" % TIMEOUT


def either(value):
    try:
        return value | None
    except TypeError:
        return "refused"


reveal_type(scaled(1000))  # expect: Literal["refused"]
reveal_type(added(1))  # expect: Literal["refused"]
reveal_type(added("a"))  # expect: Literal["refused"]
reveal_type(joined([1]))  # expect: Literal["refused"]
reveal_type(joined((1,)))  # expect: Literal["refused"]
reveal_type(formatted())  # expect: Literal["None"]
reveal_type(either({1}))  # expect: Literal["refused"]
