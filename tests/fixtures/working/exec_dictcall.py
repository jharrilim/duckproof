import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
r = R(); ns = dict(r=r); exec(compile("r." + NAME + " = 1", "", "exec"), ns); r.go()
