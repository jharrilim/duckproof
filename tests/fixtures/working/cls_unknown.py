import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
for c in json.loads("[0]"):
    k = [R][c]
    for n in DATA: setattr(k, n, 1)
R().go()
