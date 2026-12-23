import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
r = R(); list(map(functools.partial(setattr, r), DATA, DATA.values())); r.go()
