import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def fill(os):
    for o in os: setattr(o, NAME, 1)
rs = [R(), R()]; fill(rs); rs[0].go(); [r.go() for r in rs]
