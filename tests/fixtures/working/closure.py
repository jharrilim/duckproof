import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
r = R()
def fill():
    for k in DATA: setattr(r, k, 1)
fill(); r.go()
