# Calls of functions and classes of the standard library, checked against what typeshed's
# stubs say they take. Warnings: a stub's declarations are not enforced. But for what Python itself
# is known to go through as it is called: errors.
import itertools
import json
from itertools import islice


def take(n, seq):
    return tuple(islice(seq, n))


def concat(seqs):
    return itertools.chain.from_iterable(seqs)


reveal_type(take)                     # `seq` must be iterable, unless `n` fails first
reveal_type(json.dumps([1]))          # str, as declared
print(take(2, [1, 2, 3]), list(concat([[1], [2]])))


def broken():
    # Each raises when called; none of them is.
    take(2, None)                     # error: following it, the count will do


def broken_too():
    concat(None)                      # error
    json.loads()                      # warning: no signature takes no arguments
    islice([1], "a")                  # warning: `stop` is declared `int | None`


print(json.loads("1", parse_int=int))   # an argument it takes by keyword


# A stub's parameters are mostly declared through aliases and protocols (`FloatInt`,
# `StrPath`, `SupportsIndex`): followed to what they stand for, and whether `None` fits.
import os
import re
import time
from datetime import datetime


def stub_aliases():
    os.utime(None)                    # warning: an alias, imported from `_typeshed`
    datetime.fromtimestamp("1")       # warning: `FloatInt` is `float | int`


# Refuse `None`, whatever a stub says (`refuses_none.txt`): each stops what it is in.
def stub_protocol():
    time.sleep(None)                  # error


def stub_alias_path():
    os.path.exists(None)              # error


def stub_union():
    json.loads(None)                  # error


def stub_receiver():
    # Only a stub says what `re.compile` gives: not certain to fail, so what comes after is checked.
    re.compile("a").match(None)       # warning
    return len(5)                     # error


def stub_takes_none():
    # Each takes `None`: a default of a type variable, `object`, `Optional`.
    print(os.getenv("HOME", None), hash(None), sorted([2, 1], key=None))
    print(islice([1, 2], None))


stub_takes_none()
