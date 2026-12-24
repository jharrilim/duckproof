# There are two set types (3.2.6, "Set types"): a `set` can be changed, a `frozenset` cannot, and neither is a
# kind of the other. What both do is in the Library Reference, "Set Types": an operator or a method of one
# of each gives an object of the first one's type, and they are compared by what they hold.
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker with it.
import collections.abc

frozen = frozenset(["a", "b"])
plain = {"b", "c"}

# --- Which one it is.
reveal_type(isinstance(frozen, frozenset))  # expect: Literal[True]
reveal_type(isinstance(frozen, set))  # expect: Literal[False]
reveal_type(isinstance(plain, frozenset))  # expect: Literal[False]
reveal_type(isinstance(frozen, (set, frozenset)))  # expect: Literal[True]
reveal_type(type(frozen) is frozenset)  # expect: Literal[True]
reveal_type(type(frozen) is set)  # expect: Literal[False]
reveal_type(frozen.__class__ is frozenset)  # expect: Literal[True]
reveal_type(isinstance(frozen, collections.abc.Set))  # expect: Literal[True]
reveal_type(isinstance(frozen, collections.abc.MutableSet))  # expect: Literal[False]
reveal_type(isinstance(plain, collections.abc.MutableSet))  # expect: Literal[True]
reveal_type(isinstance(frozenset(), frozenset))  # expect: Literal[True]
reveal_type(hasattr(frozen, "add"))  # expect: Literal[False]

# --- What an operator gives is of the type of the first.
reveal_type(type(frozen | plain) is frozenset)  # expect: Literal[True]
reveal_type(type(plain | frozen) is set)  # expect: Literal[True]
reveal_type(type(frozen & plain) is frozenset)  # expect: Literal[True]
reveal_type(type(frozen - plain) is frozenset)  # expect: Literal[True]
reveal_type(type(plain ^ frozen) is set)  # expect: Literal[True]
reveal_type(type(frozen.union(["z"])) is frozenset)  # expect: Literal[True]
reveal_type(type(plain.intersection(frozen)) is set)  # expect: Literal[True]
reveal_type(type(set(frozen)) is set)  # expect: Literal[True]
reveal_type("c" in (frozen | plain))  # expect: Literal[True]
reveal_type("a" in (frozen & plain))  # expect: Literal[False]
reveal_type(len(frozen | plain))  # expect: Literal[3]

# --- One made of a frozen one, or its copy, is the same object.
reveal_type(frozenset(frozen) is frozen)  # expect: Literal[True]
reveal_type(frozen.copy() is frozen)  # expect: Literal[True]
reveal_type(plain.copy() is plain)  # expect: Literal[False]

# --- `|=` changes a set, and binds the name of a frozen one to another (7.2.1).
before = frozen
frozen |= {"d"}
reveal_type("d" in frozen)  # expect: Literal[True]
reveal_type("d" in before)  # expect: Literal[False]
reveal_type(frozen is before)  # expect: Literal[False]
other = plain
plain |= {"d"}
reveal_type("d" in other)  # expect: Literal[True]
reveal_type(plain is other)  # expect: Literal[True]


def without(names):
    names -= {"b"}
    return names


reveal_type("b" in without(before))  # expect: Literal[False]
reveal_type("b" in before)  # expect: Literal[True]
without(plain)
reveal_type("b" in plain)  # expect: Literal[False]

# --- One changed raises `AttributeError`: it has no such method.
outcome = "went on"
try:
    before.add("e")
except AttributeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]
outcome = "went on"
try:
    before.clear()
except AttributeError:
    outcome = "caught"
reveal_type(outcome)  # expect: Literal["caught"]


# --- Told apart where it may be either.
def frozen_or_not(items):
    if isinstance(items, set):
        items.add("added")
        return "set"
    return "frozenset"


reveal_type(frozen_or_not({"a"}))  # expect: Literal["set"]
reveal_type(frozen_or_not(frozenset(["a"])))  # expect: Literal["frozenset"]
