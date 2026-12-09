# A property cached on the object, as django's `cached_property` caches one: the descriptor is
# named after the function it is given (`func.__name__`, which a function of the project has
# from its definition), and `__get__` puts what the function gives in `instance.__dict__`
# under that name, where a read finds it next, ahead of the descriptor. Writing into the
# object's `__dict__` under a name known sets the attribute and nothing else. A function
# given another name (by `functools.wraps`, or by assigning `__name__`) is not taken to have
# its definition's.
import functools


class cached_property(object):
    def __init__(self, func, name=None):
        self.func = func
        self.name = name or func.__name__

    def __get__(self, instance, cls=None):
        if instance is None:
            return self
        res = instance.__dict__[self.name] = self.func(instance)
        return res


class Field:
    def __init__(self, max_length):
        self.max_length = max_length

    @cached_property
    def validators(self):
        return [self.max_length]


field = Field(10)
reveal_type(field.validators)  # list[Literal[10]]
reveal_type(field.max_length)  # Literal[10]
reveal_type(field.validators)  # list[Literal[10]]


def named():
    pass


def renamed():
    pass


renamed.__name__ = "other"


def decorate(func):
    @functools.wraps(func)
    def wrapper():
        return func()

    return wrapper


@decorate
def wrapped():
    pass


reveal_type(named.__name__)  # Literal["named"]
reveal_type(renamed.__name__)  # Unknown
reveal_type(wrapped.__name__)  # Unknown
