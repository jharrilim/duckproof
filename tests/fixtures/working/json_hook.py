import copy
class R:
    def go(self): return self.titel
class S:
    def __init__(self): self.titel = 1
s = S(); s.__class__ = R; s.go()
