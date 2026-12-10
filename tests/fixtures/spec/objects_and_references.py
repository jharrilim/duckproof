# Objects and references, as the Python language reference describes them (3.1): an object is
# changed only through a reference to it. Code given some objects (here `consume`, from a module
# the checker cannot see, which stands for any code it does not follow) can change those, and
# what can be reached from them, and nothing else: an object it holds no path to keeps what it
# holds, however many objects of the same kind there are, and however they were made.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from unseen import consume, items


class Meta(object):
    def __init__(self):
        self.refs = {}
        self.name = "meta"


meta = Meta()
settings = {"debug": False}
names = ["a"]

# --- One object made here, handed on: the others of its kind are not reachable from it.
consume({"n": 1})
reveal_type(settings["debug"])  # expect: Literal[False]
reveal_type(meta.refs)  # expect: dict[Never, Never]

# --- An object made anew on each pass of a loop, the last of them handed on: whichever it is,
# it is one of those, not `settings` or `meta.refs`.
last = {}
for item in items:
    last = {"n": item}
consume(last)
reveal_type(settings["debug"])  # expect: Literal[False]
reveal_type(meta.refs)  # expect: dict[Never, Never]

# --- A list of objects made in a loop, handed on: its items are reachable, the rest are not.
made = []
for item in items:
    made.append({"n": item})
consume(made)
reveal_type(settings["debug"])  # expect: Literal[False]
reveal_type(names)  # expect: list[Literal["a"]]

# --- An object of a class of the project handed on: what it holds is reachable, another object
# of the class is not.
other = Meta()
consume(other)
reveal_type(meta.name)  # expect: Literal["meta"]
reveal_type(meta.refs)  # expect: dict[Never, Never]
