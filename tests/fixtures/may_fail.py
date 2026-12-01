# A call that fails on some paths through what it calls, for the arguments it is given, gets a
# warning: whether those paths are taken is not known. On every path, it is an error.
from unseen import unknown_flag  # code the checker cannot see


class Empty:
    pass


def describe(item, verbose):
    if verbose:
        return item.name
    return "item"


print(describe(None, False))          # nothing: that path does not read `name`


def report(item):
    return describe(item, unknown_flag)


report(None)                          # warning: may fail
try:
    describe(None, unknown_flag)      # nothing: what it may raise is caught
except AttributeError:
    pass


def label(item):
    for _ in range(2):
        if unknown_flag:
            return item.title
    return "untitled"


label(Empty())                        # warning: on the paths that read `title`


# `isinstance` against builtin classes is known for an object of a class of the project.
reveal_type(isinstance(Empty(), (list, tuple)))
reveal_type(isinstance(Empty(), dict))
reveal_type(isinstance(Empty(), (dict, Empty)))

describe(Empty(), True)               # error: fails on every path
