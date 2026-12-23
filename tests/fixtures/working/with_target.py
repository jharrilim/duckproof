import contextlib
class R:
    def __init__(self):
        with contextlib.nullcontext(1) as self.titel: pass
        [self.a, *self.b] = [1,2,3]
    def go(self): return self.titel, self.a, self.b
R().go()
