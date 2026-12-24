# Sets (Library Reference, "Set Types — set, frozenset"; 6.2.6 set displays). A set holds distinct
# hashable objects: of two that are equal it holds one, the first put in. `len(s)`, `x in s`, and
# `add`, `remove`, `discard`, `pop`, `clear` and `update` do what they say to what it holds, and
# `|`, `&`, `-` and `^` make a new one. It says nothing of the order its members come in: each comes
# once, in an order that is not known.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


class User(object):
    label = "user"


class Tweet(object):
    label = "tweet"


class Point(object):
    def __init__(self, x):
        self.x = x

    def __eq__(self, other):
        return self.x == other.x

    def __hash__(self):
        return hash(self.x)


# --- What a display, `set(...)` and a comprehension hold.
models = {User, Tweet}
reveal_type(len(models))  # expect: Literal[2]
reveal_type(User in models)  # expect: Literal[True]
reveal_type(Point in models)  # expect: Literal[False]
reveal_type(Point not in models)  # expect: Literal[True]
reveal_type(len({User, User}))  # expect: Literal[1]
reveal_type(len({"a", "b", "a"}))  # expect: Literal[2]
reveal_type("a" in {"a", "b"})  # expect: Literal[True]
reveal_type("c" in {"a", "b"})  # expect: Literal[False]
reveal_type(None in {None})  # expect: Literal[True]
reveal_type(len(set([User, Tweet, User])))  # expect: Literal[2]
reveal_type(User in set((User, Tweet)))  # expect: Literal[True]
reveal_type(len(set({"a": 1, "b": 2})))  # expect: Literal[2]
reveal_type("a" in set({"a": 1}.keys()))  # expect: Literal[True]
reveal_type(len(frozenset(["a", "b"])))  # expect: Literal[2]
reveal_type("b" in frozenset(["a", "b"]))  # expect: Literal[True]
reveal_type(len(set(models)))  # expect: Literal[2]
reveal_type(User in set(models))  # expect: Literal[True]
reveal_type(len({model.label for model in [User, Tweet]}))  # expect: Literal[2]
reveal_type("user" in {model.label for model in [User, Tweet]})  # expect: Literal[True]
reveal_type(len({*["a", "b"], "c"}))  # expect: Literal[3]
reveal_type(User in set())  # expect: Literal[False]
reveal_type(len(set()))  # expect: Literal[0]

# --- Its truth: whether it holds anything.
reveal_type(bool(models))  # expect: Literal[True]
reveal_type(not set())  # expect: Literal[True]
reveal_type(not models)  # expect: Literal[False]

# --- What is put in and taken out.
seen = set()
reveal_type(User in seen)  # expect: Literal[False]
seen.add(User)
reveal_type(User in seen)  # expect: Literal[True]
reveal_type(Tweet in seen)  # expect: Literal[False]
seen.add(User)
reveal_type(len(seen))  # expect: Literal[1]
seen.add(Tweet)
reveal_type(len(seen))  # expect: Literal[2]
seen.discard(User)
reveal_type(User in seen)  # expect: Literal[False]
seen.discard(User)
reveal_type(len(seen))  # expect: Literal[1]
seen.remove(Tweet)
reveal_type(len(seen))  # expect: Literal[0]
reveal_type(bool(seen))  # expect: Literal[False]
seen.update([User], (Tweet,))
reveal_type(len(seen))  # expect: Literal[2]
copied = seen.copy()
seen.clear()
reveal_type(len(seen))  # expect: Literal[0]
reveal_type(len(copied))  # expect: Literal[2]
reveal_type(User in copied)  # expect: Literal[True]
only = {User}
reveal_type(only.pop())  # expect: type[User]
reveal_type(len(only))  # expect: Literal[0]
one_of = {User, Tweet}
reveal_type(one_of.pop())  # expect: type[User] | type[Tweet]
reveal_type(len(one_of))  # expect: Literal[1]

# --- The operators, and the methods that do the same with anything that can be gone through.
left = {"a", "b"}
right = {"b", "c"}
reveal_type(len(left | right))  # expect: Literal[3]
reveal_type(len(left & right))  # expect: Literal[1]
reveal_type("b" in left & right)  # expect: Literal[True]
reveal_type("a" in left & right)  # expect: Literal[False]
reveal_type("a" in left - right)  # expect: Literal[True]
reveal_type("b" in left - right)  # expect: Literal[False]
reveal_type(len(left - right))  # expect: Literal[1]
reveal_type("b" in left ^ right)  # expect: Literal[False]
reveal_type(len(left ^ right))  # expect: Literal[2]
reveal_type(len(left - left))  # expect: Literal[0]
reveal_type(bool(left - left))  # expect: Literal[False]
reveal_type(len(left))  # expect: Literal[2]
reveal_type(len(left.union(["c"], ["d"])))  # expect: Literal[4]
reveal_type("b" in left.difference(["b"]))  # expect: Literal[False]
reveal_type("b" in left.intersection(["b"]))  # expect: Literal[True]
reveal_type(len(left.symmetric_difference(["b", "c"])))  # expect: Literal[2]
grown = {"a"}
same = grown
grown |= {"b"}
reveal_type(len(same))  # expect: Literal[2]
grown -= {"a"}
reveal_type("a" in same)  # expect: Literal[False]
grown &= {"b", "c"}
reveal_type(len(same))  # expect: Literal[1]
grown ^= {"b", "c"}
reveal_type("c" in same)  # expect: Literal[True]
reveal_type("b" in same)  # expect: Literal[False]

# --- Comparing: `==` by what they hold, whatever the order; `<=` whether one holds all of another's.
reveal_type({"a", "b"} == {"b", "a"})  # expect: Literal[True]
reveal_type({"a", "b"} == {"a", "c"})  # expect: Literal[False]
reveal_type({"a"} != {"a", "b"})  # expect: Literal[True]
reveal_type({"a"} == frozenset(["a"]))  # expect: Literal[True]
reveal_type({"a"} <= {"a", "b"})  # expect: Literal[True]
reveal_type({"a"} < {"a"})  # expect: Literal[False]
reveal_type({"a", "b"} >= {"c"})  # expect: Literal[False]
reveal_type({"a"}.issubset(["a", "b"]))  # expect: Literal[True]
reveal_type({"a", "b"}.issuperset(["a"]))  # expect: Literal[True]
reveal_type({"a"}.isdisjoint(["b"]))  # expect: Literal[True]
reveal_type({"a"}.isdisjoint(["a"]))  # expect: Literal[False]

# --- Members that are objects: by identity, unless their class says what they are equal to.
first, second = User(), User()
people = {first, second}
reveal_type(len(people))  # expect: Literal[2]
reveal_type(first in people)  # expect: Literal[True]
reveal_type(User() in people)  # expect: Literal[False]
points = {Point(1), Point(1)}
reveal_type(len(points))  # expect: int
reveal_type(Point(1) in points)  # expect: bool
points.discard(Point(1))
reveal_type(len(points))  # expect: int

# --- Going through one: every member comes, once. Which is first is not known.
count = 0
for model in {User, Tweet}:
    count += 1
    reveal_type(model)  # expect: type[User] | type[Tweet]
    last = model
reveal_type(last)  # expect: type[User] | type[Tweet]
for model in {User}:
    reveal_type(model.label)  # expect: Literal["user"]
listed = list(models)
reveal_type(len(listed))  # expect: Literal[2]
reveal_type(listed[0])  # expect: type[User] | type[Tweet]
reveal_type(len(tuple(models)))  # expect: Literal[2]
reveal_type(list({"a"})[0])  # expect: Literal["a"]

# --- Sorted, the order is known where the comparisons are.
in_order = sorted({"b", "a", "c"})
reveal_type(in_order[0])  # expect: Literal["a"]
reveal_type(in_order[2])  # expect: Literal["c"]


def label_of(model):
    return model.label


by_label = sorted(models, key=label_of)
reveal_type(by_label[0])  # expect: type[Tweet]
reveal_type(by_label[1])  # expect: type[User]
backwards = sorted(models, key=label_of, reverse=True)
reveal_type(backwards[0])  # expect: type[User]
of_list = sorted([User, Tweet], key=lambda model: (model.label, model))
reveal_type(of_list[0])  # expect: type[Tweet]
in_place = [User, Tweet]
in_place.sort(key=label_of)
reveal_type(in_place[0])  # expect: type[Tweet]
in_place.sort(key=label_of, reverse=True)
reveal_type(in_place[0])  # expect: type[User]

# Those whose keys are equal stay as they were: in a list, whose order is known; not from a set.
ties = sorted([User, Tweet], key=lambda model: 0)
reveal_type(ties[0])  # expect: type[User]
# (Reversed too.)
ties = sorted([User, Tweet], key=lambda model: 0, reverse=True)
reveal_type(ties[0])  # expect: type[User]
tied = sorted({User, Tweet}, key=lambda model: 0)
reveal_type(tied[0])  # expect: type[User] | type[Tweet]


# --- On some paths only.
def some(flag):
    held = {"a"}
    if flag:
        held.add("b")
    reveal_type("a" in held)  # expect: Literal[True]
    reveal_type("b" in held)  # expect: bool
    reveal_type("c" in held)  # expect: Literal[False]
    reveal_type(bool(held))  # expect: Literal[True]
    reveal_type(len(held))  # expect: int


import sys

some(len(sys.argv) > 5)


# --- Each once, and those each leads to before it: a set of what was seen.
class Node(object):
    def __init__(self, label, needs):
        self.label = label
        self.needs = needs


def ordered(nodes):
    nodes = set(nodes)
    seen = set()
    ordering = []

    def visit(node):
        if node in nodes and node not in seen:
            seen.add(node)
            for need in node.needs:
                visit(need)
            ordering.append(node)

    for node in sorted(nodes, key=lambda node: node.label):
        visit(node)
    return ordering


base = Node("z", [])
user = Node("b", [base])
other = Node("a", [user, base])
found = ordered([user, other, base])
reveal_type(len(found))  # expect: Literal[3]
reveal_type(found[0].label)  # expect: Literal["z"]
reveal_type(found[2].label)  # expect: Literal["a"]
