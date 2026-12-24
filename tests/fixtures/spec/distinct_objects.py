# Which objects are one object, and which are not (3.1, 6.2.5 to 6.2.7): each display, and each
# call of a class, makes a new object, and what is done to one is not done to another. The loops
# go round a number of times that is not known, so that what they make is not followed one by one.
import sys


class Registry(object):
    def __init__(self):
        self.ready = True


class Box(object):
    def __init__(self, content):
        self.content = content


class Cache(object):
    def __init__(self):
        self.held = {}


registry = Registry()

# Dicts made in one place, and dicts made in another.
named = [{"item": registry}]
counted = [{"n": 1}]
for arg in sys.argv:
    named.append({"item": registry})
    counted.append({"n": 2})
for entry in counted:
    entry["n"] = 3
reveal_type(named[0]["item"])  # expect: Registry
reveal_type(named[-1]["item"])  # expect: Registry
reveal_type(named[0]["item"].ready)  # expect: Literal[True]
reveal_type(registry.ready)  # expect: Literal[True]

# Lists.
rows = [[registry]]
numbers = [[1]]
for arg in sys.argv:
    rows.append([registry])
    numbers.append([2])
for number in numbers:
    number.append(3)
reveal_type(rows[0][0])  # expect: Registry
reveal_type(rows[-1][0])  # expect: Registry

# Sets.
words = [{"a"}]
digits = [{1}]
for arg in sys.argv:
    words.append({"b"})
    digits.append({2})
for digit in digits:
    digit.add(3)
reveal_type(sorted(words[0])[0])  # expect: Literal["a"] | Literal["b"]

# Instances of one class.
kept = [Box(registry)]
changed = [Box(1)]
for arg in sys.argv:
    kept.append(Box(registry))
    changed.append(Box(2))
for box in changed:
    box.content = "new"
reveal_type(kept[0].content)  # expect: Registry
reveal_type(kept[-1].content)  # expect: Registry
reveal_type(changed[0].content)  # expect: str

# What an object holds, made as it is.
holders = [Box({"item": registry})]
caches = [Cache()]
for arg in sys.argv:
    holders.append(Box({"item": registry}))
    caches.append(Cache())
for cache in caches:
    cache.held["key"] = 1
reveal_type(holders[0].content["item"])  # expect: Registry
reveal_type(holders[-1].content["item"])  # expect: Registry


# A dict nothing holds once the call that made it returns.
def scratch(key):
    memo = {}
    memo[id(key)] = registry
    memo[id(memo)] = [key]
    return len(memo)


for arg in sys.argv:
    scratch(arg)
for cache in caches:
    cache.held["key"] = 2
reveal_type(registry.ready)  # expect: Literal[True]

# Two groups that share an object: what is done through one is seen through the other.
shared = {"n": 1}
left = [shared]
right = [shared]
for arg in sys.argv:
    left.append({"n": 1})
    right.append({"n": 1})
for entry in right:
    entry["n"] = "changed"
reveal_type(shared["n"])  # expect: str
reveal_type(left[0]["n"])  # expect: str
reveal_type(right[0]["n"])  # expect: str

# One object in both, made in the loop.
first = []
second = []
for arg in sys.argv:
    both = {"n": 1}
    first.append(both)
    second.append(both)
for entry in second:
    entry["n"] = "changed"
reveal_type(first[0]["n"])  # expect: str
reveal_type(second[0]["n"])  # expect: str

# Either of two objects, and then either of one of them and a third.
one = {"n": 1}
two = {"n": 1}
three = {"n": 1}
four = {"n": 1}
front = one if len(sys.argv) > 1000 else two
back = two if len(sys.argv) > 0 else three
back["n"] = "changed"
reveal_type(front["n"])  # expect: str
reveal_type(two["n"])  # expect: str
reveal_type(one["n"])  # expect: Literal[1]
reveal_type(four["n"])  # expect: Literal[1]

# Handed from one group to another, one round after it was made.
earlier = []
latest = {"n": 1}
for arg in sys.argv + ["again"]:
    earlier.append(latest)
    latest = {"n": 1}
for entry in earlier:
    entry["n"] = "changed"
reveal_type(earlier[0]["n"])  # expect: str
reveal_type(earlier[-1]["n"])  # expect: str
reveal_type(latest["n"])  # expect: Literal[1]

# Objects made in a loop that is left by `return` or an exception, as django's `get_format` does.
formats = {}


def format_of(name, modules):
    for module in modules:
        try:
            found = getattr(module, name)
            for extra in sys.argv:
                if extra not in found:
                    if isinstance(found, tuple):
                        found = list(found)
                    found.append(extra)
            formats[name] = found
            return found
        except AttributeError:
            pass
    return None


class Dates(object):
    short = ("d",)


format_of("short", [arg for arg in sys.argv] + [Dates()])
reveal_type(registry.ready)  # expect: Literal[True]
reveal_type(named[0]["item"])  # expect: Registry

# A value that may be an object a dict holds, or something not known: still that object where it
# is, and nothing has been done to it.
part = Box(1)
parts = {}
parts[id(part)] = part
parts[id(parts)] = [1]
found = parts[id(part)] if len(sys.argv) > 1000 else getattr(sys, sys.argv[0], None)
reveal_type(part.content)  # expect: Literal[1]
whole = {"part": part}
if len(sys.argv) > 1000:
    whole["part"] = getattr(sys, sys.argv[0], None)
reveal_type(part.content)  # expect: Literal[1]

# Whether they are one object.
reveal_type(named[0] is counted[0])  # expect: Literal[False]
reveal_type(left[0] is right[0])  # expect: bool

# A value from outside (a parameter, what code not followed gives) was an object before one
# made after it, which it therefore is not (3.1): handing it to code not followed does not reach
# an object made since. `sorted` and `str.splitlines` give a new list each time they are called.
import functools


def made_after(given):
    made = [1]
    ",".join(given)
    return made[0]


def sorted_after(given):
    made = sorted([2, 1])
    ",".join(given)
    return made[0]


def split_after(given, text):
    parts = text.splitlines()
    ",".join(given)
    ",".join(parts)
    return made_after(parts)


reveal_type(made_after(sys.argv))  # expect: Literal[1]
reveal_type(sorted_after(sys.argv))  # expect: Literal[1]
reveal_type(split_after(sys.argv, sys.argv[0]))  # expect: Literal[1]


# What code not followed gives may be an object made before it: what is done to it may be done
# to that one.
def handed_back():
    made = [1]
    got = functools.reduce(lambda first, second: second, [made])
    got.append(2)
    return len(made)


reveal_type(handed_back())  # expect: Literal[2]
