import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def hook(d):
    r = R(); r.__dict__ = d; return r
json.loads('{"ti' + 'tel": 1}', object_hook=hook).go()
