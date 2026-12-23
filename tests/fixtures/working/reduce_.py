import json, sys, functools, copy, types, operator
NAME = "".join(["ti", "tel"])
DATA = json.loads('{"ti' + 'tel": 1}')
class R:
    def go(self): return self.titel
functools.reduce(lambda o, k: (setattr(o, k, 1), o)[1], DATA, R()).go()
