# What the modules below share.


class Box(object):
    def __init__(self):
        self.ready = False
        self.names = []
        self.value = 0


catalog = Box()
counter = Box()
settings_box = Box()
flags = Box()
mode = "base"


# Renamed, and given an attribute under a name not known, by decorate.py as it is imported.
def greet():
    return "hi"


class Sized(object):
    size = 1
