import sys
class R:
    def go(self): return self.titel
def fill(o, names):
    for n in names: setattr(o, n, 1)
r = R(); fill(r, "titel other".split()); r.go()
