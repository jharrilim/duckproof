import sys

flag = len(sys.argv) > 5


class Box:
    def __init__(self, v=1):
        self.v = v


g = Box()


def reader():
    return g.v


g.v = "later"
reveal_type(reader())


def maker():
    return Box()


def deep(n):
    if n == 0:
        return maker()
    return deep(n - 1)


far = deep(40)
far.v = "far"
reveal_type(far.v)
other = deep(40)
reveal_type(other.v)


def setter(box):
    def inner():
        box.v = "closure"
    return inner


h = Box()
fn = setter(h)
reveal_type(h.v)
fn()
reveal_type(h.v)


def loop_return(items):
    for item in items:
        if item.v == 2:
            item.v = "found"
            return item
    return None


k1 = Box(1)
k2 = Box(2)
found = loop_return([k1, k2])
reveal_type(k2.v)
reveal_type(k1.v)


class Holder:
    shared = Box()

    def __init__(self):
        self.own = Box()


h1 = Holder()
h2 = Holder()
h1.own.v = "own"
reveal_type(h2.own.v)
reveal_type(h1.own.v)
h1.shared.v = "shared"
reveal_type(h2.shared.v)

lst = [Box()]
copy = lst.copy()
copy[0].v = "via copy"
reveal_type(lst[0].v)
copy.append(1)
reveal_type(lst)

d1 = {"a": Box()}
for key in d1:
    d1[key].v = key
reveal_type(d1["a"].v)

w = Box()
ws = [w, w]
ws[1].v = "twice"
reveal_type(w.v)

z = Box()
if flag:
    z = Box("alt")
z.v = "after"
reveal_type(z.v)

t = Box()
u = t
t = Box("new")
u.v = "old one"
reveal_type(t.v)
reveal_type(u.v)
