# Objects of the standard library's classes: what they have is what typeshed's stubs say.
import collections
import datetime
import inspect
import itertools
import pathlib
import re


def area(width, height=1):
    return width * height


# Calling a class makes an object of it; what its methods return is what the stub declares.
path = pathlib.Path("setup.cfg")
reveal_type(path)
reveal_type(path.with_suffix(".toml"))
reveal_type(path.name)
reveal_type(path.exists())

signature = inspect.signature(area)
reveal_type(signature)
reveal_type(datetime.datetime(2020, 1, 2).isoformat())

# An attribute the stub does not list is a warning: it rests on the stub.
path.exits()
signature.parametres
datetime.datetime(2020, 1, 2).isoformatt()
itertools.chain.from_iterabel([[1]])
datetime.date.fromisofrmat("2020-01-02")

# So is one a builtin value does not have.
"a, b".splitt(",")
names = ["a"]
names.appendd("b")
{"a": 1}.itemss()
(7).bitlength()

# Handed to a function that needs what it does not have: a warning, where `None` is an error.
def count_parameters(spec):
    return len(spec.parametres)


def label(value):
    return value.name


count_parameters(signature)
label("abc")


# `None` is taken out by a test, as for any value.
match = re.match("a", "abc")
reveal_type(match)
if match is not None:
    reveal_type(match.group(0))
    match.grop(0)


# Nothing is said of a name set on some object in the project, or tested for, nor of what a
# comparison gives, which `__eq__` may make anything.
class Settings:
    pass


settings = Settings()
settings.verbose = True
counts = collections.Counter("abca")
reveal_type(counts.most_common(1))
same = area(1) == area(2)
same.alias
if hasattr(path, "readlink"):
    path.readlink
path.verbose
