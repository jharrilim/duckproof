# A class statement and an import that raise, as the language reference defines them. A class
# statement calls its metaclass, and binds the class only if that returns (3.3.3, 8.8): what
# `__new__` or `__init__` raises comes out of the statement. A module whose body raises is not
# imported (5.4.1, 7.11): the import raises that, the module is taken out of `sys.modules`, and
# the next import runs its body again, from the start, keeping what the first run changed.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from registry import Model, Picky, Refused, registry

# The metaclass raises on every path: the class statement raises it, and the metaclass is as
# it was.
try:

    class Unready(Model):
        title = "unready"

    outcome = "made"
except RuntimeError:
    outcome = "refused"
reveal_type(outcome)  # expect: Literal["refused"]
reveal_type(registry.made)  # expect: None

# Its `__init__` raising does the same, after `__new__` made the class.
try:

    class Rejected(Refused):
        pass

    rejected = "made"
except TypeError:
    rejected = "refused"
reveal_type(rejected)  # expect: Literal["refused"]


# One that raises only for some classes makes the others.
class Good(metaclass=Picky):
    level = 1


reveal_type(Good.level)  # expect: Literal[1]
try:

    class BadOne(metaclass=Picky):
        level = 2

    picked = "made"
except ValueError:
    picked = "refused"
reveal_type(picked)  # expect: Literal["refused"]

# A module whose body raises: the import raises, and the module has not been imported.
try:
    import models

    imported = "imported"
except RuntimeError:
    imported = "failed"
reveal_type(imported)  # expect: Literal["failed"]
reveal_type(registry.runs)  # expect: Literal[1]
reveal_type(registry.first)  # expect: type[Early]

# Imported again, it runs again from the start: what the first run changed stays changed, and
# what it makes now is new.
registry.ready = True
import models  # noqa: E402

reveal_type(models.after)  # expect: Literal["ran"]
reveal_type(models.Article.title)  # expect: Literal["first"]
reveal_type(registry.runs)  # expect: Literal[2]
reveal_type(registry.first is models.Early)  # expect: Literal[False]
reveal_type(registry.made is models.Article)  # expect: Literal[True]

# A `from` import of a module whose body raises does the same.
registry.ready = False
try:
    from settings import name
except LookupError:
    name = "unset"
reveal_type(name)  # expect: Literal["unset"]
registry.ready = True
from settings import name  # noqa: E402

reveal_type(name)  # expect: Literal["settings"]

# --- The standard library of the Python checked (5.3, 7.11): a module every build has, on every
# platform, is imported, and a name its stub binds is there, so a branch for a Python without
# it (django's `except ImportError:` around `from functools import lru_cache`, for Python 2)
# does not run. A name it does not bind raises `ImportError`; a module a build may lack (`ssl`)
# may not be there.
try:
    from functools import lru_cache
except ImportError:
    lru_cache = None
reveal_type(lru_cache is None)  # expect: Literal[False]

try:
    import json

    have_json = True
except ImportError:
    have_json = False
reveal_type(have_json)  # expect: Literal[True]

try:
    from functools import not_in_functools  # noqa: F401
    named = True
except ImportError:
    named = False
reveal_type(named)  # expect: Literal[False]

try:
    import ssl  # noqa: F401

    have_ssl = True
except ImportError:
    have_ssl = False
reveal_type(have_ssl)  # expect: Literal[True]
