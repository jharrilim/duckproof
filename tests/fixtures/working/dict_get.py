import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
r = R(); setattr(r, NAME, 1); print(r.__dict__.get(NAME), list(vars(r).items())); r.go()
