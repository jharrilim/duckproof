class R:
    def go(self): return self.titel
T = type("T", (R,), dict(titel=1)); T().go()
