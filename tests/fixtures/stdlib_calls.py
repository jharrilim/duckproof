# Calls of functions and classes of the standard library, checked against what typeshed's
# stubs say they take. Warnings: a stub's declarations are not enforced.
import itertools
import json
from itertools import islice


def take(n, seq):
    return tuple(islice(seq, n))


def concat(seqs):
    return itertools.chain.from_iterable(seqs)


reveal_type(take)                     # `seq` must be iterable, as far as the stub is right
reveal_type(json.dumps([1]))          # str, as declared
print(take(2, [1, 2, 3]), list(concat([[1], [2]])))


def broken():
    # Each raises when called; none of them is.
    take(2, None)                     # warning: `None` is not iterable
    concat(None)                      # warning
    json.loads()                      # warning: no signature takes no arguments
    islice([1], "a")                  # warning: `stop` is declared `int | None`


print(json.loads("1", parse_int=int))   # an argument it takes by keyword
