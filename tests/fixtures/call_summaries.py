# A call that is not followed (here, a recursion past the limit on calls of one function inside
# each other) does what the function's summary says it may: what it changes is no longer
# known, and nothing else is forgotten.


class Counter(object):
    def __init__(self):
        self.count = 0
        self.name = "counter"
        self.seen = []


class Config(object):
    def __init__(self):
        self.verbose = False


CONFIG = Config()


def walk(counter, depth):
    if depth == 0:
        return counter
    if CONFIG.verbose:
        print(depth)
    counter.count = counter.count + 1
    counter.seen.append(depth)
    return walk(counter, depth - 1)


counter = Counter()
result = walk(counter, 20)
# Set by the calls not followed: it may hold what it held, or something else.
reveal_type(counter.count)
# Never set by `walk`: still what it was.
reveal_type(counter.name)
# Only read by `walk`: still what it was.
reveal_type(CONFIG.verbose)
# What it returns may be the counter it was given: writing through it reaches the counter.
result.name = 1
reveal_type(counter.name)


# What a function made and handed back holds what it was given: the caller cannot follow it
# into what was made, so what it holds is handed on.
class Box(object):
    def __init__(self):
        self.label = "box"


def pack(box, depth):
    if depth == 0:
        return [box]
    return pack(box, depth - 1)


box = Box()
packed = pack(box, 20)
reveal_type(box.label)
