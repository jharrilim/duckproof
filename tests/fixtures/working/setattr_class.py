class R:
    def go(self): return self.titel
def fill(names):
    for n in names: setattr(R, n, 1)
fill("titel other".split()); R().go()
