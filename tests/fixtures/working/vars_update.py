class R:
    def go(self): return self.titel
r = R(); vars(r).update(titel=1); r.go()
