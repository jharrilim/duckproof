import sys
import os

flag = len(sys.argv) > 5
flag2 = len(sys.argv) > 0


class Box:
    def __init__(self, v=1):
        self.v = v


a = Box()
b = Box()
x = a if flag else b
x.v = "s"
a.v = "t"
reveal_type(x.v)
reveal_type(a.v)

o = None
if flag2:
    o = Box()
    o.v = "branch"
if o:
    reveal_type(o.v)

g = Box()


def bump():
    g.v = g.v + 1


for _ in range(3):
    bump()
reveal_type(g.v)

try:
    g.v = "tried"
except Exception:
    pass
reveal_type(g.v)

e = Box()
os.path.exists(e) if False else print(e, file=open(os.devnull, "w"))
reveal_type(e.v)


def counter():
    state = [0]

    def inc():
        state.append("x")
        return state

    return inc


inc = counter()
inc()
reveal_type(inc())

rows = [[1], [2]]
for row in rows:
    row.append("s")
reveal_type(rows)
first = rows[0]
reveal_type(first)

groups = {}
groups.setdefault("k", []).append(1)
reveal_type(groups)
groups["k"].append("s")
reveal_type(groups["k"])


def fill(target, n):
    if n > 100:
        return
    target.append(n)
    fill(target, n + 1)


acc = []
fill(acc, 0)
reveal_type(acc)


def pick(c):
    if c:
        return Box("yes")
    return Box("no")


chosen = pick(flag2)
reveal_type(chosen.v)
chosen.v = 5
reveal_type(chosen.v)


class Tree:
    def __init__(self):
        self.kids = []
        self.tag = "t"

    def add(self):
        kid = Tree()
        self.kids.append(kid)
        return kid


root = Tree()
leaf = root.add().add()
leaf.tag = "leaf"
reveal_type(root.kids[0].kids[0].tag)
reveal_type(root.tag)

i = 0
chain = Box()
while i < 20:
    nxt = Box()
    nxt.v = chain
    chain = nxt
    i += 1
reveal_type(chain.v)

swap1 = Box("one")
swap2 = Box("two")
swap1, swap2 = swap2, swap1
swap1.v = "changed"
reveal_type(swap2.v)
reveal_type(swap1.v)

late = Box()


def set_late():
    late.v = "set"


callbacks = [set_late]
callbacks[0]()
reveal_type(late.v)

u1 = Box()
u2 = u1
del u1
u2.v = "kept"
reveal_type(u2.v)
