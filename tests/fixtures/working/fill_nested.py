import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def fill(o, d):
    for k, v in d.items(): setattr(o, k, v)
def outer(o): fill(o, DATA)
def main():
    r = R(); outer(r); return r.go()
main()
