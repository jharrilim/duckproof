# Thread-local data (Library Reference, `threading`): an object of `threading.local` holds the
# attributes set on it, each thread its own; in the thread that sets them it is an object like
# any other, with nothing of its own but what `object` has. A class built on it is a class like
# any other, its `__init__` run again in each thread that uses the object.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import threading
from threading import local


class Connection(object):
    def __init__(self, alias):
        self.alias = alias


# An object of its own: what is set on it is there, and nothing else is.
store = local()
store.first = Connection("first")
reveal_type(store.first.alias)  # expect: Literal["first"]
reveal_type(hasattr(store, "first"))  # expect: Literal[True]
reveal_type(hasattr(store, "second"))  # expect: Literal[False]
reveal_type(getattr(store, "second", None))  # expect: None

# Set and read by a name held in a variable, as Django's connections are.
alias = "default"
reveal_type(hasattr(store, alias))  # expect: Literal[False]
setattr(store, alias, Connection(alias))
reveal_type(hasattr(store, alias))  # expect: Literal[True]
reveal_type(getattr(store, alias).alias)  # expect: Literal["default"]
reveal_type(store.default.alias)  # expect: Literal["default"]

# What it holds is not handed on by being set on it.
held = Connection("held")
store.held = held
reveal_type(held.alias)  # expect: Literal["held"]

# It is a `threading.local`, and of that class itself.
reveal_type(isinstance(store, threading.local))  # expect: Literal[True]
reveal_type(type(store) is threading.local)  # expect: Literal[True]
reveal_type(isinstance(store, Connection))  # expect: Literal[False]

# It takes no arguments to make (`TypeError`), unless a class built on it says what they are.
try:
    local(1)
    made = True
except TypeError:
    made = False
reveal_type(made)  # expect: Literal[False]


class Settings(threading.local):
    mode = "default"

    def __init__(self, debug):
        self.debug = debug


settings = Settings(True)
reveal_type(settings.debug)  # expect: Literal[True]
reveal_type(settings.mode)  # expect: Literal["default"]
reveal_type(hasattr(settings, "other"))  # expect: Literal[False]
reveal_type(isinstance(settings, threading.local))  # expect: Literal[True]
reveal_type(Settings.__bases__[0] is threading.local)  # expect: Literal[True]
reveal_type(type(settings) is Settings)  # expect: Literal[True]

# The same class, written in Python, where `_thread` has none.
import _threading_local

pure = _threading_local.local()
pure.kept = "pure"
reveal_type(pure.kept)  # expect: Literal["pure"]
reveal_type(hasattr(pure, "other"))  # expect: Literal[False]
