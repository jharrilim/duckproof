# A handler runs only when the body raises (8.4.1). Reading a name that is bound, an attribute the
# object holds itself, a key the dict has or an item within range raises nothing (3.3.2, 6.3.2).
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import sys

some = len(sys.argv) > 1
d = {"a": 1}
def get(d, k):
    try: return d[k]
    except KeyError: return
reveal_type(get(d, "a"))  # expect: Literal[1]
reveal_type(get(d, "b"))  # expect: None
if some: d["c"] = 2
reveal_type(get(d, "c"))  # expect: Literal[2] | None
class Loud(dict):
    def __getitem__(self, k): raise KeyError(k)
reveal_type(get(Loud(a=1), "a"))  # expect: None
class P:
    def __init__(self): self.x = 1
    y = property(lambda self: self.z)
def x(o):
    try: return o.x
    except AttributeError: return "no"
def y(o):
    try: return o.y
    except AttributeError: return "no"
reveal_type(x(P()))  # expect: Literal[1]
reveal_type(y(P()))  # expect: Literal["no"]
class G(P):
    def __getattribute__(self, name): raise AttributeError(name)
reveal_type(x(G()))  # expect: Literal["no"]
def at(items, i):
    try: return items[i]
    except IndexError: return "end"
reveal_type(at([1, 2], 1))  # expect: Literal[2]
reveal_type(at([1, 2], 2))  # expect: Literal["end"]
reveal_type(at((1, 2), -2))  # expect: Literal[1]
def unbound():
    if some: v = 1
    try: return v
    except NameError: return "none"
reveal_type(unbound())  # expect: Literal[1] | Literal["none"]
class S:
    def __set__(self, o, v): pass
    def __get__(self, o, t=None): raise AttributeError("x")
class W:
    pass
w = W(); w.__dict__["x"] = 1
W.x = S()
reveal_type(x(w))  # expect: Literal["no"]
def two(d):
    try:
        first = d["a"]
        second = d["zz"]
    except KeyError:
        second = "gone"
    return second
reveal_type(two(d))  # expect: Literal["gone"]
