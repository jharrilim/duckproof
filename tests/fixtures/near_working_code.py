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



def branches(kind):
    fixed = "one"
    if fixed == "one":
        kind = not_there  # an error: this branch runs
    if kind:
        return nor_this  # an error: it runs for some kinds
    else:
        return 1


class Slotted:
    __slots__ = ("app",)


def called():
    return Slotted()()  # an error: no slot is `__call__`


def negated(vec):
    return sum(not vec)  # an error: `not` gives a `bool`


def operands(kind):
    sort = True
    return sort and on_the_right or kind  # an error: the right side is worked out


def either_side(kind):
    return 1 if kind else on_the_else  # an error: it runs for some kinds


if __name__ == "__main__":
    as_the_program()  # an error: it is run where this is the program

adapted(1)
never_sent()
reads_the_modules()
reads_its_own()
either(1)
after_a_try("a")
flags()
Child().go()
counted()
called()
