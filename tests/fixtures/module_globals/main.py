# `import pkg.a` and `import pkg.b` each bind `pkg` to the same module, `pkg` itself (7.11): not a
# name bound to something else, which a function checked on its own would not know.
import pkg.a
import pkg.b


def limit():
    reveal_type(pkg)
    reveal_type(pkg.a.LIMIT)
    return pkg.b.NAME.upper(1)


# Bound to something else besides, it may be anything when the function runs.
import pkg.a as other
other = None


def other_limit():
    reveal_type(other)


# Attribute access through `object`, around a class's own (data model 3.3.2): what it takes is
# what its stub says.
class Frozen:
    def __init__(self, value):
        object.__setattr__(self, "value", value)

    def bad(self):
        object.__setattr__(self, "value")
        object.__delattr__(self, "value", 1)
