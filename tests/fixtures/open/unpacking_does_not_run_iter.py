# `a, b = obj` runs `obj.__iter__` (or `__getitem__`), but the checker does not: what the method
# changes is not seen, so a global it sets is still "exactly None" and reading from it is an error.
import sys

_config = None


class Pair:
    def __iter__(self):
        global _config
        _config = sys                 # a side effect of being unpacked
        return iter((1, 2))


first, second = Pair()
reveal_type(_config)                  # pycheck: `None`.  Python: module


def version():
    return _config.argv


version()                             # pycheck: error[type::failing-call] this call fails: `None` has no attribute `argv`.  Python: fine
