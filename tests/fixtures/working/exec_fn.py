import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
def main():
    r = R(); exec("r." + NAME + " = 1"); return r.go()
main()
