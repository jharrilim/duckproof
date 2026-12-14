# The `if` statement (8.1): a branch runs only where its test comes out that way. A test of a
# name that holds one of several strings is evaluated for whichever it holds, so a branch is
# taken only for the strings it comes out that way for: `hasattr(obj, name)` is asked for
# each (Library Reference, `hasattr`), and a method of `str` called on it gives what it gives
# for each.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from unseen import unknown_flag


class Base(object):
    label = "base"

    def __init__(self):
        self.x = 1

    def keep(self):
        return "keep"


name = "__init__" if unknown_flag else "filter"

# --- `hasattr` asked for each string the name may hold.
if hasattr(Base, name):
    reveal_type(name)  # expect: Literal["__init__"]
else:
    reveal_type(name)  # expect: Literal["filter"]
if not hasattr(Base, name):
    reveal_type(name)  # expect: Literal["filter"]

# --- Through an object, a name the object holds itself.
base = Base()
attr = "x" if unknown_flag else "y"
if hasattr(base, attr):
    reveal_type(attr)  # expect: Literal["x"]

# --- `continue` in a loop: what follows runs only for the names the class lacks.
added = []
for each in ("__init__", "filter", "keep", "count"):
    if hasattr(Base, each):
        continue
    added.append(each)
reveal_type(added)  # expect: list[Literal["filter"] | Literal["count"]]

# --- Methods of `str`.
if name.startswith("_"):
    reveal_type(name)  # expect: Literal["__init__"]
else:
    reveal_type(name)  # expect: Literal["filter"]
if name.endswith("er"):
    reveal_type(name)  # expect: Literal["filter"]
word = "filter" if unknown_flag else ""
if word.strip():
    reveal_type(word)  # expect: Literal["filter"]
if name.isidentifier():
    reveal_type(name)  # expect: Literal["filter"] | Literal["__init__"]
