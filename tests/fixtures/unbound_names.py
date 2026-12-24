# Reading a function's variable before anything assigns it raises `UnboundLocalError`. An
# error where no path to the read assigns it; a warning where some path, of a kind that is
# likely, does not.

import os


# No path assigns it before the read.
def read_first():
    total = count + 1
    count = 0
    return total


read_first()


# An `if`/`elif` with no `else`: falls through for anything else. A warning at the definition;
# an error at a call that takes the way through.
class Model:
    pass


class Source:
    pass


def normalize(dest):
    if isinstance(dest, Model):
        constructor = "model"
    elif isinstance(dest, Source):
        constructor = "source"
    return constructor


normalize(Model())
normalize(3)


# The first time through the loop, nothing has assigned it yet.
def load(source):
    stack = [source]
    while stack:
        source = stack.pop()
        if not isinstance(source, dict):
            raise TypeError("not a dict: %r" % (key,))
        for key, value in source.items():
            stack.append(value)


load({"a": {"b": 1}})


# Reported once: past a read that did not raise, it is assigned.
def reported_once(flag):
    if flag:
        name = "set"
    first = name
    second = name
    return first + second


reported_once(True)


# Not warned: assigned in a `try` and read in its handler, unbound only if it raised first.
def in_handler(path):
    try:
        handle = open(path)
        data = handle.read()
    except OSError:
        handle = None
        data = ""
    finally:
        pass
    return data


in_handler(os.devnull)


# Not warned: a loop variable after the loop, unbound only if it did not go round.
def last_item(items):
    for item in items:
        pass
    return item


last_item([1, 2])


# Not warned: the read is under a condition that may be what makes sure it is assigned.
def confirm(forced, answer):
    if not forced:
        reply = answer
    if forced or reply == "yes":
        return True
    return False


confirm(True, "no")


# Not warned: unbound only the first time through the outer loop when the inner one does
# not go round.
def nested(rows):
    for row in rows:
        if row:
            for cell in row:
                value = cell
        else:
            value = 0
        print(value)


nested([[1], [2, 3]])


# The first iterable of a comprehension is evaluated outside it: here `i` is the parameter.
def first_iterable(i):
    return [i for i in range(i, i + 2)]


first_iterable(3)


# A comprehension's variable is not the function's: `n` here is the module's.
n = 10


def comprehension_variable():
    squares = [n * n for n in range(3)]
    return n, squares


comprehension_variable()


# Declared `global`: not the function's variable.
def global_counter():
    global counter
    counter = counter + 1 if "counter" in globals() else 0
    return counter


global_counter()


# Caught by a handler for it.
def caught():
    try:
        return missing
    except NameError:
        return None
    missing = 1


caught()


# `try`/`finally` whose body returns: the `finally` may run after any part of it.
def cleanup(path):
    try:
        handle = open(path)
        return handle.read()
    finally:
        handle.close()


cleanup(os.devnull)


# A loop over a tuple that is not empty goes round at least once: past it, the loop variable
# is assigned. Where every iteration returns, nothing gets past it.
def pick_bool(*values):
    for value in values:
        if value is not None:
            return value
    return bool(value)


pick_bool(None, None)
pick_bool(False)


# A read in a call in the arguments of another is still under the `if` it is in, which makes
# sure the name was assigned.
def relate(lookup, rels):
    keys = None
    if rels:
        keys = rels
        values = rels
    if keys:
        return lookup(zip(keys, values))
    return None


relate(list, [1])
relate(list, [])


# Past a loop that did not go round, inside another loop: not the first time through the outer
# loop, whose body assigns the name before the read.
def attributes(paths):
    found = []
    for path in paths:
        for piece in path:
            try:
                attr = getattr(found, piece)
            except AttributeError:
                pass
        found.append(attr)
    return found


attributes([["append"]])


# What `*` and `**` unpack is read as any other name is, whatever is known of what it holds.
def taking(*args, **options):
    return args, options


def unpacks_not_known(flag, given):
    if flag:
        options = given
    return taking(size=1, **options)


def unpacks_known(flag):
    if flag:
        options = {"a": 1}
    return taking(size=1, **options)


def unpacks_items(flag):
    if flag:
        items = [1]
    return taking(*items)


def unpacks_assigned(flag):
    options = {}
    if flag:
        options = {"a": 1}
    return taking(**options)
