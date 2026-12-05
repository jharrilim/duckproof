# What the builtins that convert a value give, as Python declares it: `int`, `float` and `bool`
# always give one of their own; `str` and `repr` give a `str`, or what an object's own method
# gives. A value written out is converted as Python would.
import os
import sys


class Shown(object):
    def __str__(self):
        return "shown"

    def __bool__(self):
        return False


class Fancy(str):
    def shout(self):
        return self.upper()


class Styled(object):
    def __str__(self):
        return Fancy("styled")


class Plain(object):
    pass


reveal_type(int(" 12 "))
reveal_type(int(os.environ["N"]))
reveal_type(float(2))
reveal_type(str(12) + "px")
reveal_type(str(None))
reveal_type(str(Shown()))
reveal_type(bool(Shown()))
reveal_type(str(Plain()))
# A `str` its own method gives may be of a subclass, which has more than `str` does.
str(Styled()).shout()


def anything(value):
    return str(value)


anything(Styled()).shout()

# `x or default` is the default where `x` is `None`: never `None` itself.
level = os.environ.get("LEVEL") or "info"
reveal_type(level)
level.upper()

# A dict known key by key holds what its entries do, of whatever kinds.
settings = {}
settings["host"] = os.environ.get("HOST") or "localhost"
settings["port"] = int(os.environ.get("PORT") or 5432)
reveal_type(settings)
reveal_type(settings["port"])


# A call to a function defined further down is checked once the module has run. Each such
# call rests on its own arguments: the declared exception beside it does not make the `None`
# any less certain.
def failure_page():
    error = sys.exc_info()[1]
    return escape(repr(error)), escape(None)  # error: `None` has no `replace`


def escape(text):
    return text.replace("&", "&amp;")
