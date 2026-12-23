class R:
    def __init__(self, titel, b):
        for k, v in list(locals().items()):
            object.__setattr__(self, k, v)
    def go(self): return self.titel
R(1,2).go()
