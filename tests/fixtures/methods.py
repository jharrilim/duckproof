class Counter:
    def __init__(self, start=0):
        self.count = start
        self.items = []

    def increment(self, by=1):
        self.count += by
        return self.count

    def add(self, item):
        self.items.append(item)

    def describe(self, *, prefix):
        return prefix + "!"


# Keyword arguments and literal defaults.
counter = Counter(start=5)
reveal_type(counter.count)
reveal_type(Counter().count)

# Methods bind `self`, and what they do to it is carried back.
reveal_type(counter.increment)
reveal_type(counter.increment())
reveal_type(counter.increment(by=10))
reveal_type(counter.count)
counter.add("a")
counter.add("b")
reveal_type(counter.items)
reveal_type(counter.describe(prefix="hi"))

# Arguments that do not fit the parameters.
counter.describe("hi")
counter.describe()
counter.increment(amount=1)
counter.increment(1, by=2)
counter.increment(1, 2)
counter.missing()


# Keyword arguments are checked against duck constraints too.
class Flat:
    def __init__(self, x):
        self.x = x


def slope(coords, scale=1):
    return coords.x / coords.y * scale


slope(coords=Flat(1))
