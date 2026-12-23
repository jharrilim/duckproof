import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def fill(o):
    for k in DATA:
        setattr(o, k, 1); yield k
r = R(); list(fill(r)); r.go()
