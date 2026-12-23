class R:
    def go(self): return self.titel
r = R(); exec("r.titel = 1"); r.go()
