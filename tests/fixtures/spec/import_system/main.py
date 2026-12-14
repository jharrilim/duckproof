# The import system, as the Python language reference describes it (chapter 5): a module runs
# once, where it is first imported, and is then taken from `sys.modules`; importing a
# submodule runs its packages first and binds it on its package; relative imports, `__all__`,
# circular imports, `sys.modules` entries replaced, `importlib.import_module` and
# `__import__`, a module's `__getattr__` (PEP 562), namespace packages, and imports inside
# functions, which run only when the function does.
#
# `log.events` records, in order, which modules ran. Each `# expect:` is what Python
# determines at that point; the conformance test (tests/spec.rs) compares the checker's
# answer with it, and has Python confirm it.
import importlib

import log

reveal_type(__name__)  # expect: Literal["__main__"]

# --- 5.3.1: the module cache. A module runs once; importing it again gives the same module.
import once
import once as again

reveal_type(once.runs)  # expect: Literal[1]
reveal_type(again is once)  # expect: Literal[True]
reveal_type(log.events)  # expect: list[Literal["once"]]

# --- 5.2, 5.4.2: importing a submodule runs its package first, binds the package's name,
# and makes the submodule an attribute of the package, over a variable of the same name.
import pkg.sub

reveal_type(log.events)  # expect: list[Literal["once"] | Literal["pkg"]]
reveal_type(pkg.attr)  # expect: Literal["pkg attr"]
reveal_type(pkg.sub.value)  # expect: Literal["sub value"]
reveal_type(pkg.sub.__name__)  # expect: Literal["pkg.sub"]
import pkg.sub as alias

reveal_type(alias.value)  # expect: Literal["sub value"]
reveal_type(pkg.shadow)  # expect: Literal["variable"]
import pkg.shadow

reveal_type(pkg.shadow.value)  # expect: Literal["shadow module"]

# --- `from package import name`: a name the package has, or else a submodule, imported.
from pkg import attr, sub2

reveal_type(attr)  # expect: Literal["pkg attr"]
reveal_type(sub2.value)  # expect: Literal["sub2 value"]
reveal_type(pkg.sub2 is sub2)  # expect: Literal[True]

# --- 5.7: relative imports, resolved against the module's package.
from pkg import rel

reveal_type(rel.value)  # expect: Literal["sub value"]
reveal_type(rel.package)  # expect: Literal["pkg"]
reveal_type(rel.sub_value)  # expect: Literal["sub value"]

# --- `from module import *`: the names in `__all__`, or else those not starting with `_`.
from star import *
from star_plain import *

reveal_type(listed)  # expect: Literal["listed"]
reveal_type(_private_listed)  # expect: Literal["private listed"]
reveal_type("unlisted" in globals())  # expect: Literal[False]
reveal_type(public)  # expect: Literal["public"]
reveal_type("_private" in globals())  # expect: Literal[False]

# --- 5.3.1: a module may put something else in `sys.modules` under its name; importing it
# gives that.
import replaced

reveal_type(replaced.kind)  # expect: Literal["replacement"]

# --- 5.3: a circular import sees the module that imports it as far as it has run.
import cyc_a
import cyc_b

reveal_type(cyc_b.early)  # expect: Literal[1]
reveal_type(cyc_b.saw_second)  # expect: Literal[False]
reveal_type(cyc_a.second)  # expect: Literal[2]

# --- `importlib.import_module` runs and gives the module named; `__import__` gives the
# top-level package.
sub3 = importlib.import_module("pkg.sub3")
reveal_type(sub3.value)  # expect: Literal["sub3 value"]
reveal_type(log.events)  # expect: list[Literal["once"] | Literal["pkg"] | Literal["sub3"]]
top = __import__("pkg.sub")
reveal_type(top is pkg)  # expect: Literal[True]

# --- 3.3.2.1 (PEP 562): a module's `__getattr__` answers names it does not have, for
# `from module import name` too.
import lazymod
from lazymod import anything

reveal_type(lazymod.real)  # expect: Literal["real"]
reveal_type(lazymod.other)  # expect: Literal["lazy other"]
reveal_type(anything)  # expect: Literal["lazy anything"]

# --- 5.2.2: a directory without `__init__.py` is a namespace package.
import ns.part

reveal_type(ns.part.value)  # expect: Literal["namespace part"]


# --- An import in a function runs when the function does, and binds a local name; one in a
# function that never runs never runs.
def load_late():
    import late

    return late.value


def never_called():
    import neverrun


reveal_type("late" in log.events)  # expect: Literal[False]
reveal_type(load_late())  # expect: Literal["late value"]
reveal_type("late" in log.events)  # expect: Literal[True]
reveal_type("late" in globals())  # expect: Literal[False]
reveal_type("neverrun" in log.events)  # expect: Literal[False]
import late

reveal_type(late.value)  # expect: Literal["late value"]


# A module first imported by a call runs there, once, however many times the call runs.
def import_twice():
    import twice

    return twice.runs


reveal_type(import_twice())  # expect: Literal[1]
reveal_type(import_twice())  # expect: Literal[1]
import counter

reveal_type(counter.twice)  # expect: Literal[1]


def import_looped():
    import looped

    return looped.runs


for _ in range(3):
    import_looped()
reveal_type(counter.looped)  # expect: Literal[1]


# A class body runs where the class statement is, and an import in it with it.
class Holder(object):
    import inclass

    value = inclass.value


reveal_type(Holder.value)  # expect: Literal["in class value"]
reveal_type(counter.in_class)  # expect: Literal[1]

# `import_module` with a name worked out, or relative to a package given; `__import__` with a
# `fromlist` gives the submodule itself.
built = importlib.import_module("%s.%s" % ("pkg", "built"))
reveal_type(built.value)  # expect: Literal["built value"]
rel2 = importlib.import_module(".rel2", package="pkg")
reveal_type(rel2.value)  # expect: Literal["rel2 value"]
reveal_type(pkg.rel2 is rel2)  # expect: Literal[True]
sub4 = __import__("pkg.sub4", fromlist=["sub4"])
reveal_type(sub4.value)  # expect: Literal["sub4 value"]

# --- 5.4.4: what Python puts in a module's namespace before it runs: its name, the package it
# is in (`""` for one at the top level), its docstring or `None`.
reveal_type(pkg.__name__)  # expect: Literal["pkg"]
reveal_type(pkg.__package__)  # expect: Literal["pkg"]
reveal_type(once.__package__)  # expect: Literal[""]
reveal_type(once.__name__)  # expect: Literal["once"]
reveal_type(log.__doc__)  # expect: None
reveal_type(lazymod.__doc__)  # expect: Literal["A module that answers names it does not have."]

# --- A module is one object, whichever name reaches it; another module is another.
reveal_type(log is once)  # expect: Literal[False]
reveal_type(pkg.sub is alias)  # expect: Literal[True]

# --- A module has the names it has bound, and those its `__getattr__` answers.
reveal_type(hasattr(once, "runs"))  # expect: Literal[True]
reveal_type(hasattr(once, "missing"))  # expect: Literal[False]
reveal_type(getattr(once, "missing", None))  # expect: None
reveal_type(getattr(lazymod, "later"))  # expect: Literal["lazy later"]
reveal_type(hasattr(lazymod, "_hidden"))  # expect: Literal[False]
reveal_type(hasattr(lazymod, "shown"))  # expect: Literal[True]


# --- A module is loaded once, where it is first imported, and stays in `sys.modules` (5.3.1):
# one first imported inside a method Python calls (`__hash__`, when the object becomes a dict
# key) is loaded there, with what it imports at its own module level, whatever else the method
# changed. Importing it again gives the module it loaded, and the class its body made.
class Hashed:
    calls = 0

    def __hash__(self):
        import hashed  # noqa: F401

        Hashed.calls += 1
        return 1


keyed = {Hashed(): "key"}
import hashed_dep  # noqa: E402

reveal_type(hashed_dep.Loaded)  # expect: type[Loaded]
