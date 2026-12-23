import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def fill(*a, **k): setattr(*a)
r = R(); fill(r, NAME, 1); r.go()
