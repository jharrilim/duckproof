class R:
    def go(self): return self.titel
r = R(); list(map(lambda kv: setattr(r, *kv), [("titel",1)])); r.go()
