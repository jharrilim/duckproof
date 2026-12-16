# An attribute holds what the assignments to it give (7.2, 3.3.2): in every method, one of what
# each of them gives, whatever way it is written.
import collections


class Pool:
    async def close(self): ...


def make():
    return Pool()


def number():
    return 3


class Store:
    def __init__(self, names, flag):
        self.items = []
        self.by_name = {}
        self.seen = set(names)
        self.counts = collections.defaultdict(int)
        self.count = 0
        self.ratio = 1 / 2
        self.label = f"{names}"
        self.pair = (1, "a")
        self.pool = make()
        self.number = number()
        self.either = [] if flag else {}
        self.first = self.second = []
        self.third, self.fourth = {}, names
        self.added = []
        self.perhaps = None
        self.nothing = None
        self.given = names
        self.mixed = []

    def change(self, value):
        self.items = list(value)
        self.added += [value]
        self.perhaps = Pool()
        self.mixed = value

    async def look(self):
        reveal_type(self.items)
        reveal_type(self.by_name)
        reveal_type(self.seen)
        reveal_type(self.counts)
        reveal_type(self.count)
        reveal_type(self.ratio)
        reveal_type(self.label)
        reveal_type(self.pair)
        reveal_type(self.pool)
        reveal_type(self.number)
        reveal_type(self.either)
        reveal_type(self.first)
        reveal_type(self.second)
        reveal_type(self.third)
        reveal_type(self.added)
        reveal_type(self.perhaps)
        # Not known: given nothing else, or something that is not.
        reveal_type(self.nothing)
        reveal_type(self.fourth)
        reveal_type(self.given)
        reveal_type(self.mixed)

    async def use(self):
        self.items.append(1, 2)
        self.by_name.get()
        self.seen.add()
        self.added.append()
        self.pool.close()
        # What is in it is not said.
        self.items[0].anything
        self.by_name["a"].anything

    async def close(self):
        if self.perhaps is not None:
            self.perhaps.close()
            self.perhaps = None
        reveal_type(self.perhaps)


# What a class that inherits from it gives counts too.
class Base:
    def __init__(self):
        self.items = []

    def look(self):
        reveal_type(self.items)


class Sub(Base):
    def reset(self):
        self.items = None
