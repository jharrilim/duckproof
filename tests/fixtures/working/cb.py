import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def each(d, f):
    for k, v in d.items(): f(k, v)
r = R(); each(DATA, lambda k, v: setattr(r, k, v)); r.go()
