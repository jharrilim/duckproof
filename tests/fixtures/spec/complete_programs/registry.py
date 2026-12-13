# What the programs below share: an object made when this module is imported.


class Registry(object):
    def __init__(self):
        self.ready = False
        self.names = []
        self.settings = None


registry = Registry()
# Filled by the modules that register themselves as they are imported.
catalog = Registry()
