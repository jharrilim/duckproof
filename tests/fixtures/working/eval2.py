import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def main():
    r = R(); eval("setattr(o, n, 1)", {"o": r, "n": NAME}); return r.go()
main()
