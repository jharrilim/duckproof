class Box:
    def __init__(self):
        self.v = 1


a = Box()
slots = [None]
slots[0] = a
slots[0].v = "s"
reveal_type(a.v)

b = Box()
d = {}
d.setdefault("k", b).v = "s"
reveal_type(b.v)

c = Box()
d2 = {}
d2.update(k=c)
d2["k"].v = "s"
reveal_type(c.v)

e = Box()
tuple([e])[0].v = "s"
reveal_type(e.v)

f = Box()
f.me = f
f.me.v = "s"
reveal_type(f.v)

g = Box()


class Holder:
    ref = g


Holder.ref.v = "s"
reveal_type(g.v)

h = Box()


def poke(box=h):
    box.v = "s"


poke()
reveal_type(h.v)

i = Box()


class Wrapper:
    def __init__(self, inner):
        self.inner = inner

    def __getitem__(self, index):
        return self.inner

    @property
    def prop(self):
        return self.inner


Wrapper(i)[0].v = "s"
reveal_type(i.v)
j = Box()
Wrapper(j).prop.v = "s"
reveal_type(j.v)
