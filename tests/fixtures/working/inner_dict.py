import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
class H:
    def __init__(self, o): self.d = o.__dict__
r = R(); H(r).d.update(DATA); r.go()
