import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
import threading
def fill(o): setattr(o, NAME, 1)
r = R(); t = threading.Thread(target=fill, args=(r,)); t.start(); t.join(); r.go()
