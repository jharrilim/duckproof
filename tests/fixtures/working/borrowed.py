class R:
    def go(self): return self.titel
class S:
    titel = 1
    go = R.go
S().go()
