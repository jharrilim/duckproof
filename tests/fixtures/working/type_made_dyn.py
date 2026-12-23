class R:
    def go(self): return self.titel
def make(d): return type("T", (R,), d)
make(dict([("titel",1)]))().go()
