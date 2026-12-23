import pickle
class R:
    def go(self): return self.titel
r = R(); r.__setstate__({}) if hasattr(r, "__setstate__") else None
import copyreg
o = copyreg.__newobj__(R); o.__dict__ = {"titel": 1}; o.go()
