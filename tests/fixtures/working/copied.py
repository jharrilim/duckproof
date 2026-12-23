import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
r = R(); setattr(r, NAME, 1); c = copy.copy(r); c.go(); copy.deepcopy(r).go()
