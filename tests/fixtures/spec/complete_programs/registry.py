# What the programs below share: an object made when this module is imported.


class Registry(object):
    def __init__(self):
        self.ready = False
        self.names = []
        self.settings = None


registry = Registry()
# Filled by the modules that register themselves as they are imported.
catalog = Registry()


class Signal(object):
    def __init__(self):
        self.receivers = []
        self.connected = False

    def connect(self, receiver):
        self.connected = True
        self.receivers.append(receiver)


# Connected to by the modules that import them, in whichever program imports them.
saved = Signal()
changed = Signal()
# Changed by a module this program imports after changing it itself.
queue = Registry()
# Handed to code the checker does not follow by a module another program imported.
box = Registry()
# Changed by a module that another module imports.
extras = Registry()


# Written by admin.py's own code, and by a module that admin.py imports first.
class Defaults(object):
    mode = "plain"


# Handed to code the checker does not follow by another program, and by a module this one
# imports last.
def describe(item):
    return str(item)


def stamp(target):
    target.stamped = True


class Plain(object):
    pass


# Changed by marker.py's own code, in its program, in ways the checker does not follow.
def greet():
    return "hi"


class Sized(object):
    size = 1

    def grow(self):
        Sized.size = 2


class Named(object):
    size = 1


class Pickled(object):
    size = 1


def counter():
    count = [0]

    def bump():
        count[0] += 1
        return count[0]

    return bump


def tally():
    total = 0

    def add():
        nonlocal total
        total += 1
        return total

    return add


bump = counter()
add = tally()
add_more = tally()


# Changed by wrapper.py as it is imported, in whichever program imports it.
def welcome():
    return "hello"


class Tagged(object):
    kind = "plain"
