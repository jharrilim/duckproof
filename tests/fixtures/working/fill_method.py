import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
class F:
    def __init__(self, t): self.t = t
    def run(self, d):
        for k in d: setattr(self.t, k, 1)
r = R(); F(r).run(DATA); r.go()
