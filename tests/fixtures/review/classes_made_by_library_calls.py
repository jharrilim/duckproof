# Classes made or handed back by calls into the standard library, as django's fields and
# exceptions are. `type(name, bases, namespace)` with bases not known makes a class all the
# same, one that inherits from something not known (django's `subclass_exception`), not a
# value not known at all. A decorator its stub declares to give back the class it is handed
# (`functools.total_ordering`) gives back that class, so that its subclasses and objects are
# followed (django's `Field`). `isinstance(None, C)` is false for an abstract class of the
# library that asks for a method `None` has not (django's `isinstance(choices,
# collections.Iterator)`).
import collections.abc
import functools
import sys


def subclass_exception(name, parents):
    return type(name, parents, {"__module__": "here"})


DoesNotExist = subclass_exception("DoesNotExist", tuple(sys.argv[1:]) or (Exception,))
reveal_type(DoesNotExist)  # type[DoesNotExist]


@functools.total_ordering
class Version:
    def __init__(self, n):
        self.n = n

    def __lt__(self, other):
        return self.n < other.n

    def __eq__(self, other):
        return self.n == other.n


class Release(Version):
    def __init__(self, n, name):
        super(Release, self).__init__(n)
        self.name = name


reveal_type(Version(1).n)  # Literal[1]
reveal_type(Release(2, "two").n)  # Literal[2]
reveal_type(Version(1) > Version(2))  # Literal[False]


def listed(choices=None):
    if isinstance(choices, collections.abc.Iterator):
        choices = list(choices)
    return choices or []


reveal_type(listed())  # list[Never]
