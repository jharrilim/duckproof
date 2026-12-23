class R:
    def __init_subclass__(cls): cls.titel = 1
    def go(self): return self.titel
class S(R): pass
S().go()
