# `isinstance` against a tuple of classes the module holds under a name is decided as it is
# for the tuple written out. Undecided, the branch that iterates was taken to be reachable
# for any value, and following `Value(1)` warned that `1` may not be iterable. Found in
# peewee (`multi_types`).
import types

multi_types = (list, tuple, frozenset, set, range, types.GeneratorType)


class Value(object):
    def __init__(self, value, unpack=True):
        self.value = value
        self.multi = unpack and isinstance(self.value, multi_types)
        if self.multi:
            self.values = [item for item in self.value]
        else:
            self.values = None


reveal_type(Value(1).multi)  # Literal[False]
reveal_type(Value([1]).multi)  # Literal[True]
reveal_type(isinstance(None, types.GeneratorType))  # Literal[False]
