# A loop that defines a function, or calls one that does, settles. Each pass through it made
# a new function and a new frame for it to close over, so no two passes ended alike; once
# out of passes, the loop took nothing the program held as known. Found in peewee, where
# `_resolve_model_columns` builds converters in a loop and `Value.__init__` then lost
# `multi_types`.
LIMIT = 10


def adder(n):
    return lambda x: x + n


def build(names):
    handlers = {}
    for name in names:
        handlers[name] = adder(1)
    return handlers


def callbacks(names):
    found = []
    for name in names:
        def show():
            return name
        found.append(show)
    return found


def checked(n):
    def check():
        return n
    return n


def count(items):
    for item in items:
        checked(item)
    return LIMIT


build(["a", "b"])
callbacks(["a"])
reveal_type(count([1, 2]))  # Literal[10]
reveal_type(LIMIT)  # Literal[10]
