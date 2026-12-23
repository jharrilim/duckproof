import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def fill(o, d):
    for k, v in d.items(): setattr(type(o), k, v)
r = R(); fill(r, DATA); r.go()
