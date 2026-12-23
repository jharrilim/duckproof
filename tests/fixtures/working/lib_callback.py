import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def fill(o):
    setattr(o, NAME, 1); return o
r = R(); list(map(fill, [r])); r.go(); sorted([r], key=lambda o: (fill(o), 0)[1]); r.go()
