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
