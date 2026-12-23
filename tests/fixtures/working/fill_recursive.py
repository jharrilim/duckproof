import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def fill(o, ks):
    if not ks: return
    setattr(o, ks[0], 1); fill(o, ks[1:])
r = R(); fill(r, list(DATA) + ["zz"] * 40); r.go()
