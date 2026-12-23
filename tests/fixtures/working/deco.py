import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def filled(f):
    @functools.wraps(f)
    def w(o, *a):
        setattr(o, NAME, 1); return f(o, *a)
    return w
class Q:
    @filled
    def go(self): return self.lab
def use(o): return o.go()
r = R(); filled(use)(r)
