# A function that hands on its `*args` and `**kwargs` whole, and uses them for nothing else,
# passes on what it was given. When it runs for a call that is followed, that is known, and
# the call it makes is followed with it. Constructors that hand everything to their base's
# (`super().__init__(*args, **kwargs)`) and decorators' wrappers are the usual ones. Before,
# such a call was not followed at all: the object being made escaped, and peewee's `Table`,
# `Select` and `ValuesList` were all unknown wherever they were made.


class Source(object):
    def __init__(self, alias=None):
        self._alias = alias


class Table(Source):
    def __init__(self, name, *args, **kwargs):
        self.name = name
        super(Table, self).__init__(*args, **kwargs)


reveal_type(Table("users"))
reveal_type(Table("users", alias="u")._alias)
Table("users", "u", "extra")              # error: `__init__` takes 0 to 1 positional arguments
Table("users", alais="u")                 # error: unexpected keyword argument `alais`


def logged(func):
    def wrapper(*args, **kwargs):
        return func(*args, **kwargs)
    return wrapper


@logged
def add(a, b):
    return a + b


reveal_type(add(1, 2))
add(1)                                    # error: missing `b`


# `**kwargs` used for something else as well: what is handed on of it is not what was given,
# but what it holds where the call is made, when its keys are known then; `*args` is handed on
# as given. Peewee's `SqliteDatabase.__init__` takes `isolation_level` out of its `kwargs` this
# way before calling its base's.
def popping(*args, **kwargs):
    kwargs.pop("debug", None)
    return Source(*args, **kwargs)


reveal_type(popping("a", debug=True))
popping(1, 2, debug=True)                 # error: takes 0 to 1 positional arguments


# A tuple, list or dict written out and unpacked is the same as its items written out.
Source(*("a",))
Source(**{"alias": "a"})
Source(*["a", "b"])                       # error: takes 0 to 1 positional arguments


# `functools.wraps(wrapped)(wrapper)` gives `wrapper` itself: a decorator written with it is
# followed as one written without it.
import functools


def traced(func):
    @functools.wraps(func)
    def inner(*args, **kwargs):
        return func(*args, **kwargs)
    return inner


@traced
def scale(value, factor):
    return value * factor


reveal_type(scale(2, 3))
scale(2)                                  # error: missing `factor`
