import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
o = copy.copy(types.SimpleNamespace(titel=1)); r = R(); r.__dict__.update(vars(o)); r.go()
