import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
store = []
def keep(o): store.append(o)
def flush():
    for o in store: setattr(o, NAME, 1)
r = R(); keep(r); flush(); r.go()
