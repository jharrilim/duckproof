# What stands next to code that works and must still be said: each line marked fails when it runs.
import enum
from somewhere import Interface


def take(n):
    return n


def reads_the_modules():
    def inner():
        return take[0]  # the module's function: an error

    return inner()


def reads_its_own():
    def inner():
        return held.missing  # an error once it is called, with an `int`

    held = 5
    return inner()


class Plain:
    pass


class Empty:
    pass


def wants_size(thing):
    return thing.size


def either(flag):
    # Whichever it is, it fails: an error.
    return wants_size(Plain() if flag else Empty())


def after_a_try(text):
    try:
        raise ImportError(text)
    except ImportError:
        text = ""
    return not_defined(text)  # an error: the handler goes on


@enum.global_enum
class Flag(enum.IntFlag):
    DEBUG = 1


def flags():
    return DEBUG, RELEASE  # `RELEASE`: an error


_super = super


class Child(Plain):
    def go(self):
        return _super(Child, self).gone()  # an error


def counted():
    def add():
        nonlocal count
        count += 1

    return count  # an error: nothing has set it
    count = 0


class Opens(Interface):
    # What calling the class gives is up to `Interface`: nothing is said of `it.name()`.
    def name():
        "Its name."


def adapted(thing):
    it = Opens(thing, None)
    return it.name()


def never_sent():
    held = {}

    async def fill():
        held["a"] = 1

    fill().close()
    return held["a"]  # an error: the body never ran


class Param[T](list[T], Generic[U]):  # `Generic` and `U`: errors
    pass


adapted(1)
never_sent()
reads_the_modules()
reads_its_own()
either(1)
after_a_try("a")
flags()
Child().go()
counted()
