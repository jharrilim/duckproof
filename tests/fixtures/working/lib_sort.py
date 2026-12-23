import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def fill(o):
    setattr(o, NAME, 1); return 0
rs = [R()]; rs.sort(key=fill); rs[0].go()
