"""8.6. The match statement: patterns tried in order, what each binds, and what holds in its body."""
import sys
from collections import OrderedDict, defaultdict, deque
from dataclasses import dataclass

unsure = len(sys.argv) > 5


class Point:
    __match_args__ = ("x", "y")

    def __init__(self, x, y):
        self.x = x
        self.y = y


class Named:
    def __init__(self, name):
        self.name = name


# 8.6.4.3, 8.6.4.5: a literal is compared with `==`, `None`, `True` and `False` with `is`.
def literal(subject):
    match subject:
        case 1:
            return "one"
        case "a" | "b":
            return "letter"
        case None:
            return "none"
        case True:
            return "true"
        case -2.5:
            return "minus"
        case _:
            return "other"


reveal_type(literal(1))  # expect: Literal["one"]
reveal_type(literal("b"))  # expect: Literal["letter"]
reveal_type(literal(None))  # expect: Literal["none"]
reveal_type(literal(True))  # expect: Literal["one"]
reveal_type(literal(-2.5))  # expect: Literal["minus"]
reveal_type(literal([]))  # expect: Literal["other"]


# None matches: nothing runs, and what comes after does.
def none_matches(subject):
    found = "before"
    match subject:
        case 1:
            found = "one"
        case 2:
            found = "two"
    return found


reveal_type(none_matches(2))  # expect: Literal["two"]
reveal_type(none_matches(3))  # expect: Literal["before"]


# 8.6.4.4: a name takes the subject; 8.6.4.2: `as` takes what the pattern before it matched.
match [1, "two"]:
    case [int() as first, second] as whole:
        reveal_type(first)  # expect: Literal[1]
        reveal_type(second)  # expect: Literal["two"]
        reveal_type(whole)  # expect: list[Literal[1] | Literal["two"]]
        reveal_type(len(whole))  # expect: Literal[2]


# Nothing is bound by a pattern that does not match; what a guard sees is bound first, and stays.
def bound_when(subject):
    taken = "before"
    match subject:
        case (taken, 2):
            return taken
        case taken if taken == 5:
            return taken
    return taken


reveal_type(bound_when((1, 2)))  # expect: Literal[1]
reveal_type(bound_when(5))  # expect: Literal[5]
reveal_type(bound_when("x"))  # expect: Literal["x"]


def not_bound(subject):
    taken = "before"
    match subject:
        case (taken, 2):
            pass
    return taken


reveal_type(not_bound((1, 3)))  # expect: Literal["before"]


# 8.6.3: the subject is evaluated once.
class Counter:
    def __init__(self):
        self.asked = 0

    def ask(self):
        self.asked += 1
        return self.asked


counter = Counter()
match counter.ask():
    case 3:
        reached = "third"
    case 2:
        reached = "second"
    case 1:
        reached = "first"
reveal_type(reached)  # expect: Literal["first"]
reveal_type(counter.asked)  # expect: Literal[1]


# 8.6.4.6: a dotted name is compared with.
class Colour:
    RED = "red"
    BLUE = "blue"


def colour(subject):
    match subject:
        case Colour.RED:
            return 1
        case Colour.BLUE:
            return 2
    return 3


reveal_type(colour("red"))  # expect: Literal[1]
reveal_type(colour("blue"))  # expect: Literal[2]
reveal_type(colour("green"))  # expect: Literal[3]


# 8.6.4.8: a sequence, of the length written. Not a string, nor what is no sequence.
def sequence(subject):
    match subject:
        case []:
            return "empty"
        case [one]:
            return one
        case [first, *middle, last]:
            return (first, middle, last)
        case _:
            return "not one"


reveal_type(sequence([]))  # expect: Literal["empty"]
reveal_type(sequence((7,)))  # expect: Literal[7]
reveal_type(sequence((1, 2, 3, "z")))  # expect: tuple[Literal[1], list[int], Literal["z"]]
reveal_type(sequence((1, 2)))  # expect: tuple[Literal[1], list[Never], Literal[2]]
reveal_type(sequence("ab"))  # expect: Literal["not one"]
reveal_type(sequence(b"ab"))  # expect: Literal["not one"]
reveal_type(sequence({1, 2}))  # expect: Literal["not one"]
reveal_type(sequence({1: 2}))  # expect: Literal["not one"]
reveal_type(sequence(None))  # expect: Literal["not one"]
reveal_type(sequence(iter([1])))  # expect: Literal["not one"]
reveal_type(sequence(Point(1, 2)))  # expect: Literal["not one"]
reveal_type(sequence(deque([4])))  # expect: int


# 8.6.4.9: a mapping with the keys written; others may be there, and `**` takes them.
def mapping(subject):
    match subject:
        case {"kind": "point", "at": (x, y)}:
            return (x, y)
        case {"kind": kind, **others}:
            return (kind, len(others), "kind" in others)
        case {}:
            return "mapping"
    return "not one"


reveal_type(mapping({"kind": "point", "at": (3, 4), "more": 1}))  # expect: tuple[Literal[3], Literal[4]]
reveal_type(mapping({"kind": "line", "to": 1}))  # expect: tuple[Literal["line"], Literal[1], Literal[False]]
reveal_type(mapping({"to": 1}))  # expect: Literal["mapping"]
reveal_type(mapping({}))  # expect: Literal["mapping"]
reveal_type(mapping([("kind", 1)]))  # expect: Literal["not one"]
reveal_type(mapping(OrderedDict()))  # expect: Literal["mapping"]


# A key a `defaultdict` would make is not there.
made = defaultdict(int)
match made:
    case {"absent": value}:
        there = value
    case _:
        there = "absent"
reveal_type(there)  # expect: Literal["absent"]
reveal_type(len(made))  # expect: Literal[0]


# 8.6.4.10: a class, asked with `isinstance`; keywords are attributes, positions what
# `__match_args__` names. One without the attribute does not match.
def by_class(subject):
    match subject:
        case Point(0, y=0):
            return "origin"
        case Point(x, 0):
            return x
        case Point(x=a, y=b):
            return (a, b)
        case Named(title=t):
            return t
        case Named(name=n):
            return n
        case int(n) | str(n):
            return n
        case bool() | float():
            return "number"
        case dict(d):
            return len(d)
    return None


reveal_type(by_class(Point(0, 0)))  # expect: Literal["origin"]
reveal_type(by_class(Point(4, 0)))  # expect: Literal[4]
reveal_type(by_class(Point(1, "b")))  # expect: tuple[Literal[1], Literal["b"]]
reveal_type(by_class(Named("n")))  # expect: Literal["n"]
reveal_type(by_class(6))  # expect: Literal[6]
reveal_type(by_class("s"))  # expect: Literal["s"]
reveal_type(by_class(True))  # expect: Literal[True]
reveal_type(by_class(1.5))  # expect: Literal["number"]
reveal_type(by_class({"a": 1}))  # expect: Literal[1]
reveal_type(by_class(None))  # expect: None


# A subclass matches, and inherits `__match_args__`; a dataclass is given one, of its fields.
class Deep(Point):
    pass


@dataclass
class Pair:
    left: int
    right: object = None


def of_pair(subject):
    match subject:
        case Pair(1, None):
            return "one"
        case Pair(left, Pair(inner)):
            return (left, inner)
        case Pair(right=r):
            return r


reveal_type(by_class(Deep(8, 0)))  # expect: Literal[8]
reveal_type(of_pair(Pair(1)))  # expect: Literal["one"]
reveal_type(of_pair(Pair(2, Pair(3))))  # expect: tuple[Literal[2], Literal[3]]
reveal_type(of_pair(Pair(2, "r")))  # expect: Literal["r"]


# 8.6.6: the first case whose guard holds too.
def guarded(subject):
    match subject:
        case int(n) if n > 10:
            return "large"
        case int(n) if n < 0:
            return "negative"
        case int():
            return n


reveal_type(guarded(11))  # expect: Literal["large"]
reveal_type(guarded(-1))  # expect: Literal["negative"]
reveal_type(guarded(4))  # expect: Literal[4]


# Where which one matches is not known, each body has what its own pattern says.
either = "text" if unsure else Named("n") if len(sys.argv) > 4 else None


def kind_of(subject):
    match subject:
        case str(s):
            return s
        case Named(name=n):
            return (n, subject.name)
        case None:
            return subject


reveal_type(kind_of(either))  # expect: Literal["text"] | tuple[Literal["n"], Literal["n"]] | None

several = (1, "a") if unsure else ("b",) if len(sys.argv) > 4 else 3
match several:
    case (one, two):
        ended = two
    case (one,):
        ended = one
    case one:
        ended = one
reveal_type(ended)  # expect: Literal["a"] | Literal["b"] | Literal[3]


# What an attribute was found to be holds for the attribute.
class Holder:
    def __init__(self, held):
        self.held = held


holder = Holder(Named("in") if unsure else None)
match holder.held:
    case None:
        reveal_type(holder.held)  # expect: None
match holder:
    case Holder(held=None):
        reveal_type(holder.held)  # expect: None


# A name bound in every alternative; the way out of a loop, and of a function.
def alternatives(subject):
    match subject:
        case ("get", n) | ("put", _, n) | {"n": n}:
            return n
    return None


reveal_type(alternatives(("get", 1)))  # expect: Literal[1]
reveal_type(alternatives(("put", 0, "v")))  # expect: Literal["v"]
reveal_type(alternatives({"n": 2.5}))  # expect: Literal[2.5]
reveal_type(alternatives(("put", 0)))  # expect: None

seen = []
for item in (1, "skip", 2, None, 3):
    match item:
        case str():
            continue
        case None:
            break
        case number:
            seen.append(number)
reveal_type(len(seen))  # expect: Literal[2]
reveal_type(number)  # expect: Literal[2]


# What a pattern asks may raise, which ends the statement there.
class Slotted:
    __match_args__ = ("only",)
    only = 1


def raised(work):
    try:
        work()
    except TypeError:
        return "TypeError"
    except NameError:
        return "NameError"
    return "none"


def too_many():
    match Slotted():
        case Slotted(a, b):
            return a


def no_positions():
    match Named("n"):
        case Named(a):
            return a


def not_reached():
    match 1:
        case Named(a):
            return a


reveal_type(raised(too_many))  # expect: Literal["TypeError"]
reveal_type(raised(no_positions))  # expect: Literal["TypeError"]
reveal_type(raised(not_reached))  # expect: Literal["none"]


# `match` and `case` are names elsewhere.
match = {"case": 1}
case = match["case"]
reveal_type(case)  # expect: Literal[1]
