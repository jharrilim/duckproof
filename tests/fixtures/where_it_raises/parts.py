def label(u):
    return u.nmae.upper()
def total(u):
    n = u.name
    return n + 1
def apply(f, x):
    return f(x)
def handed(g):
    return apply(g, 1)
def many(xs):
    a, b = xs
    return a
def alias(v):
    w = v
    return w.nmae
def shadow(us):
    for u in [1, 2]:
        print(u)
    for u in us:
        print(u.nmae)
def has(xs):
    return "a" in xs
def plus(a):
    return a + 1
def method(u):
    return u.greet(1)
class G:
    def greet(self): return 1
def d1(u): return d2(u)
def d2(u): return d3(u)
def d3(u): return d4(u)
def d4(u): return d5(u)
def d5(u): return d6(u)
def d6(u): return d7(u)
def d7(u): return u.nmae
def ev(u):
    k = [u]
    return d5(k[0])
def unpacked(us):
    first, *_ = us
    return label(first)
def tested(u):
    if hasattr(u, "nmae"):
        print(u.nmae)
    return label(u)
def in_loop(us, short):
    for u in us:
        if short:
            print(u.nmae)
        else:
            print(u.nmae.lower())
