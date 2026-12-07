# `object()` is a new object of `object` itself, as a sentinel is made: never the same object as
# a string, number, collection or object of the project, and not callable. A builtin value is an
# instance of a class of the standard library its type's stub inherits from (`dict` of
# `Mapping`). Before, `object()` was not known, nor was `isinstance(d, Mapping)`, so a test of
# either went both ways.
from collections.abc import Mapping, Sequence

MISSING = object()
reveal_type(MISSING)
table = {"k": 1}
found = table.get("k", MISSING)
reveal_type(found is MISSING)
reveal_type("a" is not MISSING)
reveal_type(callable(MISSING))
reveal_type(isinstance(table, Mapping))
reveal_type(isinstance([1], Sequence))
reveal_type(isinstance(table, Sequence))
