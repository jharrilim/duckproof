# 8.4: when something raises, control goes to the handler at once. What ran before the raise
# stays done, whoever did it and however deep, and nothing after it is done: a handler, a
# `finally` body (8.4.4) and what follows a `with` that swallows the exception (8.5) start from
# what was last written, not from where the statement began.
import sys

import shared

some = len(sys.argv) > 0


class Log(object):
    ran = 0
    extra = 0


class Holder(object):
    def __init__(self):
        self.v = 0


box = {"k": 0}
items = []
holder = Holder()
count = 0


def reset():
    global count
    Log.ran = 0
    Log.extra = 0
    box["k"] = 0
    holder.v = 0
    count = 0


def write(n):
    global count
    Log.ran = n
    box["k"] = n
    holder.v = n
    count = n


def always(n):
    write(n)
    raise KeyError("x")


def on_some_paths(n):
    if some:
        write(n)
        raise KeyError("x")


def deeper(n):
    on_some_paths(n)


def puts_back(n):
    write(n)
    if some:
        raise KeyError("x")
    write(0)


# Every path raises.
reset()
try:
    always(1)
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[1]
    reveal_type(box["k"])  # expect: Literal[1]
    reveal_type(holder.v)  # expect: Literal[1]
    reveal_type(count)  # expect: Literal[1]

# One path does, and the others change nothing.
reset()
try:
    on_some_paths(2)
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[2]
    reveal_type(box["k"])  # expect: Literal[2]
    reveal_type(holder.v)  # expect: Literal[2]
    reveal_type(count)  # expect: Literal[2]

# Further down.
reset()
try:
    deeper(3)
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[3]
    reveal_type(box["k"])  # expect: Literal[3]
    reveal_type(count)  # expect: Literal[3]

# What the paths that return put back is not put back.
reset()
try:
    puts_back(4)
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[4]
    reveal_type(box["k"])  # expect: Literal[4]
    reveal_type(count)  # expect: Literal[4]

# A `finally` body starts there too, and what it writes is what the handler around it sees.
reset()
try:
    try:
        on_some_paths(5)
    finally:
        reveal_type(Log.ran)  # expect: Literal[5]
        reveal_type(box["k"])  # expect: Literal[5]
        reveal_type(count)  # expect: Literal[5]
        Log.ran = 50
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[50]
    reveal_type(box["k"])  # expect: Literal[5]

# A handler that does not match is passed by.
reset()
try:
    try:
        on_some_paths(6)
    except ValueError:
        Log.ran = 60
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[6]
    reveal_type(count)  # expect: Literal[6]


# So is one in the function called.
def handles_another(n):
    try:
        on_some_paths(n)
    except ValueError:
        write(0)


reset()
try:
    handles_another(7)
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[7]
    reveal_type(count)  # expect: Literal[7]


class Swallows(object):
    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return True


# After a `with` that swallows the exception.
reset()
with Swallows():
    on_some_paths(8)
    write(80)
reveal_type(Log.ran)  # expect: Literal[8]
reveal_type(box["k"])  # expect: Literal[8]
reveal_type(count)  # expect: Literal[8]

# From inside a comprehension, and an argument.
reset()
try:
    [on_some_paths(9) for _ in (1, 2)]
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[9]
    reveal_type(count)  # expect: Literal[9]

reset()
try:
    items.append(on_some_paths(10))
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[10]
    reveal_type(len(items))  # expect: Literal[0]


# A handler in a function, over a variable of that function.
def outer():
    seen = "no"

    def inner():
        nonlocal seen
        if some:
            seen = "yes"
            raise KeyError("x")

    try:
        inner()
    except KeyError:
        return seen
    return "returned"


reveal_type(outer())  # expect: Literal["yes"]


# A new attribute, and one taken away.
def adds():
    if some:
        Log.added = 11
        holder.added = 11
        raise KeyError("x")


try:
    adds()
except KeyError:
    reveal_type(hasattr(Log, "added"))  # expect: Literal[True]
    reveal_type(hasattr(holder, "added"))  # expect: Literal[True]


def takes_away():
    global count
    if some:
        del Log.extra
        del holder.added
        del count
        raise KeyError("x")


reset()
try:
    takes_away()
except KeyError:
    reveal_type(hasattr(Log, "extra"))  # expect: Literal[False]
    reveal_type(hasattr(holder, "added"))  # expect: Literal[False]
    try:
        count
        bound = True
    except NameError:
        bound = False
    reveal_type(bound)  # expect: Literal[False]


# An object made on the way, and what it was given.
def makes():
    if some:
        box["made"] = {"deep": 12}
        raise KeyError("x")


try:
    makes()
except KeyError:
    reveal_type(box["made"]["deep"])  # expect: Literal[12]


# Found by a call to itself.
def down(n):
    if n == 0:
        write(13)
        raise KeyError("x")
    down(n - 1)


reset()
try:
    down(40)
except KeyError:
    reveal_type(Log.ran)  # expect: Literal[13]
    reveal_type(box["k"])  # expect: Literal[13]
    reveal_type(count)  # expect: Literal[13]

# The body of a module (5.4.1), which raises part way.
try:
    import half
except ValueError:
    pass
reveal_type(shared.count)  # expect: Literal[1]
reveal_type(shared.Log.ran)  # expect: Literal[2]
reveal_type(shared.box["k"])  # expect: Literal[3]
