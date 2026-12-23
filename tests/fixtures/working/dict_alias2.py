import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def ns(o): return o.__dict__
r = R(); ns(r).update(DATA); r.go()
