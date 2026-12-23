class R:
    def __init__(self, **kw): vars(self).update(kw)
    def go(self): return self.titel
R(titel=1).go()
