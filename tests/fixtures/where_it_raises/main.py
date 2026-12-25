"""Each line under `if input()` fails. The last place shown for it is the line Python raises at."""
import parts
from parts import label, total
class User:
    def __init__(self, name): self.name = name
def row(u): return [label(u)]
def table(us): return [row(u) for u in us]
def direct(u): return u.nmae
def two(u): return direct(u)
def index(xs):
    return xs[5]
def outer(xs):
    return index(xs)
def add(a, b):
    return a + b
def adds(a):
    return add(a, 1)
def later(us):
    for u in us:
        total(u)
def none(x=None):
    return x.upper()
class Shelf:
    def __init__(self, user): self.user = user
    def show(self): return self.line(self.user)
    def line(self, given): return label(u=given)
def rebound(u, other):
    first = u.name
    u = other
    return u.nmae + first
def either(u, short):
    if short:
        return u.nmae
    return u.nmae.lower()
if input(): print(table([User("a")]))
if input(): two(User("a"))
if input(): outer([1])
if input(): adds("x")
if input(): later([User("b")])
if input(): none()
if input(): two(None)
if input(): label(User("c"))
if input(): parts.handed(1)
if input(): parts.many(5)
if input(): parts.alias(User("a"))
if input(): parts.shadow([User("a")])
if input(): parts.has(3)
if input(): parts.plus(User("a"))
if input(): parts.method(parts.G())
if input(): parts.d1(User("a"))
if input(): parts.ev(User("a"))
if input(): Shelf(User("a")).show()
if input(): Shelf(1).line(User("a"))
if input(): rebound(User("a"), User("b"))
if input(): either(User("a"), True)
if input(): either(User("a"), False)
if input(): parts.unpacked([User("a")])
if input(): parts.tested(User("a"))
if input(): parts.in_loop([User("a")], False)
