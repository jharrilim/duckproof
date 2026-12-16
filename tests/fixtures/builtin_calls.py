# What a builtin function or a method of a builtin value takes is known for every version of Python
# 3: a call that does not fit raises `TypeError`, wherever the value came from.
def collect(found):
    items = []
    items.append(1, 2)


def by_name():
    print("a", stop="")


def count():
    return len()


def update():
    {}.update({}, {})


# As far as the annotation holds.
def add(names: list[str]):
    names.append()


# Python 2 takes these.
def order(items):
    ordered = sorted(items, lambda a, b: 0)
    ordered.sort(cmp=None)


# One of several, each of which takes none.
def either(flag):
    held = [] if flag else {1}
    held.clear(1)
    held.pop(1, 2)
