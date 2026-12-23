import inspect, json, re, types, collections, unittest.mock
class A:
    def __init__(self): self.x = 1
class B(A):
    def __init__(self): super().__init__(); self.only_b = 2
class Mx:
    def __init__(self): self.from_mx = 3
class C(A, Mx):
    def __init__(self): A.__init__(self); Mx.__init__(self)
def f(o):
    if isinstance(o, A) and type(o) is B: return o.only_b
    if isinstance(o, A) and isinstance(o, Mx): return o.from_mx
f(B()); f(C())
def g(o):
    if isinstance(o, A):
        o = Other()
        return o.other_thing
    if not isinstance(o, A): return o.other_thing
class Other:
    other_thing = 5
g(A()); g(Other())
def h(o):
    if isinstance(o, A):
        try: return o.neverhere
        except AttributeError: return 0
    if isinstance(o, A) or o.other_thing: return 1
h(A()); h(Other())
class S(str):
    extra_on_s = 1
def i(v):
    if isinstance(v, str): return v.extra_on_s
i(S("a"))
def j(v):
    if isinstance(v, dict): return v.move_to_end
j(collections.OrderedDict())
def k(v):
    if isinstance(v, dict) and getattr(v, "zzz", None): return v.zzz
k({})
class D(dict):
    __getattr__ = dict.__getitem__
def l(v):
    if isinstance(v, dict): return v.magic_key
l(D(magic_key=1))
m = re.match("(a)", "a"); m.group(1).upper(); m.re.pattern
def n(v: str): return v.not_str_at_all
class N: not_str_at_all = 1
n(N())
for p in inspect.signature(f).parameters.values(): p.kind.description
def lo(o):
    if isinstance(o, Late): return o.late_one
class Late:
    def __init__(self): self.late_one = 1
lo(Late())
def two(o):
    a = o
    if isinstance(a, A): return a.x
two(A())
def loop(os):
    for o in os:
        if isinstance(o, A): continue
        o.other_thing
loop([A(), Other()])
class Node:
    def __init__(self): self.kids = []
    def walk(self, o):
        while isinstance(o, Node): o = Other()
        return o.other_thing
Node().walk(Node())
