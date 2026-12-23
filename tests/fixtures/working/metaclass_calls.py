def deco(cls):
    for n in ("titel",): setattr(cls, n, 1)
    return cls
@deco
class R:
    def go(self): return self.titel
R().go()
