# objects handed to code not followed
import json, functools, pickle, copy
class A:
    def __init__(self): self.x = 1
class B(A):
    def __init__(self): super().__init__(); self.late_b = 2
def deco(o): o.__dict__.update(put_here=1); return o
a = A(); functools.reduce(lambda p, q: p, [a]); setattr(a, "by_name", 1); a.by_name
b = B(); json.dumps(b, default=lambda o: 1); b.late_b
c = deco(A()); print(c); c.put_here
class Slot:
    def __init__(self): self.box = A()
    def run(self): print(self.box); return self.box.x
Slot().run()
class G:
    def __init__(self): self.t = 1
    def __getattr__(self, n): return 1
g = G(); print(g); g.whatever
def tweak(o): o.tweaked = 1
d = A(); tweak(d); print(d); d.tweaked
e = copy.copy(b); e.late_b
def cb(f, o): f(o)
h = A(); cb(tweak, h); h.tweaked
class P:
    def __init__(self): vars(self)["dyn_v"] = 3
p = P(); print(p); p.dyn_v
class K:
    def __init__(self, **k): self.__dict__.update(k)
k = K(kw_attr=1); print(k); k.kw_attr
