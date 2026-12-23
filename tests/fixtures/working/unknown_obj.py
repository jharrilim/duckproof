import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
rs = {"a": R()}
for k in json.loads('["a"]'):
    o = rs[k]
    for n in DATA: setattr(o, n, 1)
rs["a"].go()
