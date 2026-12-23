class R:
    def __new__(cls):
        o = object.__new__(cls); o.titel = 1; return o
    def go(self): return self.titel
R().go()
