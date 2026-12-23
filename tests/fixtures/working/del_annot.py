class R:
    titel: int
    def go(self): return self.titel
def f(r): r.titel = 1
r = R(); f(r); r.go()
