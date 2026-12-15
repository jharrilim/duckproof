# A `for` loop over an empty list, tuple, set or dict does not run its body (8.3): where what is
# gone through may be one of two, and one of them is empty, every item is one of the other's.
# Where a key is not known to be in a dict, `dict.get` and `dict.pop` give the default (Library
# Reference, mapping types), and a `defaultdict` what its factory makes.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from collections import defaultdict
import os


class Box(object):
    def __init__(self):
        self.value = None


def filler(box):
    def fill():
        box.value = 1

    return fill


key = os.environ.get("NOT_SET_ANYWHERE", "key")

# --- The default, empty.

numbers = {}
numbers["a", "b"] = [7]
for number in numbers.get(("a", "b"), []):
    reveal_type(number)  # expect: Literal[7]
for number in numbers.pop(("a", "b"), []):
    reveal_type(number)  # expect: Literal[7]

tuples = {}
tuples[key] = (7,)
for number in tuples.get(key, ()):
    reveal_type(number)  # expect: Literal[7]

sets = {}
sets[key] = {7}
for number in sets.get(key, set()):
    reveal_type(number)  # expect: Literal[7]

dicts = {}
dicts[key] = {"x": 7}
for name in dicts.get(key, {}):
    reveal_type(name)  # expect: Literal["x"]
for number in dicts.get(key, {}).values():
    reveal_type(number)  # expect: Literal[7]
for name, number in dicts.get(key, {}).items():
    reveal_type(name)  # expect: Literal["x"]
    reveal_type(number)  # expect: Literal[7]

# --- What `defaultdict` makes.

made = defaultdict(list)
made["a", "b"].append(7)
for number in made["a", "b"]:
    reveal_type(number)  # expect: Literal[7]
reveal_type(made["a", "b"][0])  # expect: Literal[7]

# --- Other ways of going through it.

again = {}
again[key] = [7]
reveal_type([number for number in again.get(key, [])])  # expect: list[Literal[7]]
reveal_type(list(again.get(key, [])))  # expect: list[Literal[7]]
reveal_type(tuple(again.get(key, [])))  # expect: tuple[Literal[7]]
reveal_type(sorted(again.get(key, [])))  # expect: list[Literal[7]]
reveal_type(max(again.get(key, [])))  # expect: Literal[7]
for at, number in enumerate(again.get(key, [])):
    reveal_type(number)  # expect: Literal[7]
for number in iter(again.get(key, [])):
    reveal_type(number)  # expect: Literal[7]
more = []
more.extend(again.get(key, []))
reveal_type(more)  # expect: list[Literal[7]]
reveal_type([] + again.get(key, []))  # expect: list[Literal[7]]
(only,) = again.get(key, [])
reveal_type(only)  # expect: Literal[7]
reveal_type(again.get(key, [])[0])  # expect: Literal[7]
reveal_type(again.get(key, []).pop())  # expect: Literal[7]

# --- Functions waiting under a key, as django's app registry keeps them.

waited = Box()
waiting = defaultdict(list)
waiting["app", "model"].append(filler(waited))
for function in waiting.pop(("app", "model"), []):
    function()
reveal_type(waited.value)  # expect: None | Literal[1]

asked = Box()
waiting = {}
waiting["app", "model"] = [filler(asked)]
for function in waiting.get(("app", "model"), []):
    function()
reveal_type(asked.value)  # expect: None | Literal[1]

# --- One that something may have put an item in, through another name.

shared = []
named = {key: shared}
named[key].append(7)
for number in shared:
    reveal_type(number)  # expect: Literal[7]
for number in named.get(key, []):
    reveal_type(number)  # expect: Literal[7]

# --- Both empty: the body does not run.

ran = False
for number in {}.get(key, []):
    ran = True
reveal_type(ran)  # expect: Literal[False]
