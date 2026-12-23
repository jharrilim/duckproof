class R:
    def go(self): return self.titel
def deco(cls, d):
    cls.__dict__; [type.__setattr__(cls, k, v) for k, v in d.items()]
deco(R, {"titel": 1}); R().go()
