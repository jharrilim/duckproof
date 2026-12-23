import functools
class R:
    def go(self): return self.titel
r = R(); functools.partial(setattr, r)("titel", 1); r.go()
