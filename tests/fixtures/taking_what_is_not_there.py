# Taking an item out of a collection, or asking where one is, raises where it is not there.
def lists():
    names = ["a"]
    names.pop()
    names.pop()


def by_index():
    row = [1, 2]
    row[2] = 3


def by_deletion():
    row = [1, 2]
    del row[2]


def by_value():
    names = ["a", "b"]
    names.remove("c")


def a_string():
    return "a=b".index(":")


def sets():
    seen = {"a"}
    seen.remove("b")


def dicts():
    held = {"a": 1}
    del held["b"]


def largest(rows):
    return max(rows)


largest([1])
largest([])


# Said once, where it is read.
def augmented():
    row = [1]
    row[1] += 1


# One of two, neither of which holds it; and here one does.
def neither(flag):
    names = ["a"] if flag else ("b", "c")
    return names.index("d")


def one_of_them(flag):
    names = ["a"] if flag else ("b", "d")
    return names.index("d")


def caught(names):
    try:
        ["a"].remove("b")
    except ValueError:
        return None


def not_caught():
    try:
        ["a"].remove("b")
    except KeyError:
        return None


# A body that waits at a `yield` still holds what nothing else can reach.
def waits():
    own = []
    given = []
    yield given
    given.pop()
    own.pop()
