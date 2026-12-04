# `getattr(obj, "name")` and `hasattr(obj, "name")` read the attribute, so on an object
# whose class has a property under that name they run its getter. duckproof runs a property's
# getter on `obj.name` (infer.rs `read_property`) but not through these builtins: what the
# getter changes is not seen, and `hasattr` is taken to be true for a getter that raises
# AttributeError.
#
# was: reveal_type at line 28 is `Literal[False]`, at 31 `Literal[True]`, and at 36
#          `Literal["logged in"]`; at 52 `Literal[0]` and at 70 `Literal[False]`.
# Python:  True, False, 'anonymous', 1, True.


class Lazy:
    def __init__(self):
        self.loaded = False

    @property
    def data(self):
        self.loaded = True
        return [1, 2]

    @property
    def user(self):
        raise AttributeError("no user on this request")


a = Lazy()
getattr(a, "data")                  # runs the getter
reveal_type(a.loaded)               # Literal[False] (Python: True)

b = Lazy()
reveal_type(hasattr(b, "user"))     # Literal[True] (Python: False)

status = "anonymous"
if hasattr(b, "user"):
    status = "logged in"
reveal_type(status)                 # Literal["logged in"] (Python: 'anonymous')


# The same `getattr` (infer/call.rs, the `("getattr", [object, attr])` builtin, which only
# calls `lookup_attribute`) runs no other hook either: not `__getattr__`, not `__get__`.
class Proxy:
    def __init__(self):
        self.hits = 0

    def __getattr__(self, name):
        self.hits += 1
        return name


p = Proxy()
getattr(p, "anything")
reveal_type(p.hits)                 # Literal[1]: `__getattr__` is followed now


class Tracked:
    def __get__(self, obj, owner):
        obj.touched = True
        return 1


class Host:
    attr = Tracked()

    def __init__(self):
        self.touched = False


h = Host()
getattr(h, "attr")
reveal_type(h.touched)              # Literal[True]: `__get__` is followed now
