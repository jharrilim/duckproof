import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
import pickle
r = R(); setattr(r, NAME, 1); pickle.loads(pickle.dumps(r)).go()
