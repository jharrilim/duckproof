# A handler starts from where some statement of the `try` body began or ended, or where the
# body was left, at any depth of the body (in a loop, an `if`), as Python may raise in any of
# them. A statement that follows no function body changing what was there leaves each object it
# changed as it was or as it is after it, its stores being its own; one that follows such a body
# may leave it between any two of the body's stores, each done whole or not at all, so each object
# it stored to holds what it held at some moment of the statement. Before, what such a statement
# changed was not known in the handler, nor after it; and earlier still, nothing the body changed.
table = {"a": 1}


def normalized(keys):
    out = {}
    for key in keys:
        try:
            out[table[key]] = key
        except KeyError:
            out[0] = key
    return out


reveal_type(normalized(["a", "b"]))


class Point(object):
    def __init__(self):
        self.x = 1


def parse(text):
    return int(text)


point = Point()
try:
    point.x = "set"
    parse(input())
    point.x = None
except ValueError:
    reveal_type(point.x)


class Counter(object):
    def __init__(self):
        self.count = 0
        self.items = []

    def add(self, item):
        self.items.append(item)
        self.count = len(self.items)


counter = Counter()
try:
    counter.add("a")
except ValueError:
    reveal_type(counter.count)
    reveal_type(counter.items)
