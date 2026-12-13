# What the modules below share.


class Box(object):
    def __init__(self):
        self.ready = False
        self.names = []
        self.value = 0


catalog = Box()
counter = Box()
settings_box = Box()
mode = "base"
