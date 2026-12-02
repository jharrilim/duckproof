# Guards whose answer is certain: `hasattr` on `None`, `isinstance(x, object)`,
# `isinstance(C, type)`.
class A:
    name = "a"


def label(x):
    if hasattr(x, "name"):
        return x.name
    return "?"


def anything(x):
    if isinstance(x, object):
        return 1
    return x.name


def a_class(x):
    if isinstance(A, type):
        return 1
    return x.name


reveal_type(label(None))
reveal_type(anything(None))
reveal_type(a_class(None))
