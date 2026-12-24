# `try` and `with`: what their bodies do is followed, and what a handler would catch is not reported.
import sys


class Point:
    def __init__(self, x):
        self.x = x


def parse(text):
    return int(text)


# What the body binds is known after it; a handler that binds it too joins in.
try:
    count = parse("3")
except ValueError:
    count = None
reveal_type(count)                    # Literal[3] | None

try:
    label = "ok"
except KeyError:
    label = 0
else:
    extra = "ran"
reveal_type(label)                    # "ok": nothing in the body can raise
reveal_type(extra)

# A handler starts from wherever the body was left: before or after any statement of it.
state = Point(1)
try:
    state.x = "set"
    parse(input())
    state.x = None
except ValueError:
    reveal_type(state.x)              # either of the two, or what it was before
    state.x = 0
reveal_type(state.x)

# A failure the handler catches is not reported; the body ends there.
nothing = None
try:
    nothing.missing
    reached = False
except AttributeError:
    reached = True
reveal_type(reached)                  # Literal[True]

try:
    Point()                           # caught: a wrong call is a TypeError (a warning)
except TypeError:
    pass

try:
    Point()                           # error: `except Exception` aside, nothing here catches a TypeError
except (KeyError, ValueError):
    pass

try:
    1 / 0
except ZeroDivisionError:
    pass

try:
    (1, 2)[5]
except LookupError:
    pass

try:
    nothing.missing                   # caught by a bare `except`
except:
    pass

# A handler that does not catch it leaves the error to be reported.
try:
    nothing.missing                   # error
except KeyError:
    pass

# Nor does a handler catch what is raised in `else`, in a handler, or in `finally`.
try:
    pass
except AttributeError:
    pass
else:
    nothing.other                     # error


# What a parameter is read for in a `try` is not required when a handler may take over.
def name_or_none(item):
    try:
        return item.name
    except AttributeError:
        return None


reveal_type(name_or_none)
name_or_none(None)                    # fine
reveal_type(name_or_none(None))


def name_of(item):
    try:
        return item.name
    finally:
        pass


reveal_type(name_of)
name_of(None)                         # error: nothing catches it


# `finally` runs on the way out of a `return`.
class Counter:
    def __init__(self):
        self.closed = False

    def close(self):
        self.closed = True


def use(counter):
    try:
        return 1
    finally:
        counter.close()


shared = Counter()
use(shared)
reveal_type(shared.closed)            # Literal[True]


def first_or_default(items, default):
    for item in items:
        try:
            return parse(item)
        except ValueError:
            continue
        finally:
            default = 0
    return default


reveal_type(first_or_default([input()], None))


# After an import that may fail into a handler, the rest of the body is not known to run.
try:
    import a_module_that_is_not_there
    1 / 0
except ImportError:
    pass


# `with` on an object of the project runs its `__enter__` and `__exit__`.
class Session:
    def __init__(self):
        self.open = False
        self.uses = 0

    def __enter__(self):
        self.open = True
        return self

    def __exit__(self, kind, value, traceback):
        self.open = False


session = Session()
with session as current:
    reveal_type(current.open)         # Literal[True]
    current.uses = 1
reveal_type(session.open)             # Literal[False]
reveal_type(session.uses)


def run(job):
    with Session():
        return job.go()               # `__exit__` runs on the way out


reveal_type(run)
run(None)                             # error: `__exit__` returns nothing, so it is not caught


# One whose `__exit__` may return something true may catch what the body raises.
class Quiet:
    def __enter__(self):
        return self

    def __exit__(self, kind, value, traceback):
        return True


after = 0
with Quiet():
    nothing.missing                   # caught
    after = 1
reveal_type(after)                    # Unknown: the body may have been left before


# A context manager from outside the project is taken to let exceptions through, unless it is
# named for catching them.
with open(sys.argv[0]) as handle:
    reveal_type(handle)               # Unknown
    opened = True
reveal_type(opened)

import contextlib

with contextlib.suppress(AttributeError):
    nothing.missing                   # not reported

with open(sys.argv[0]):
    nothing.missing                   # error
