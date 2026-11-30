class Box:
    def __init__(self):
        self.v = 1


def poke(b):
    b.v = "s"
    return 0


def first(x, y):
    return x.v


a = Box()
reveal_type(first(a, poke(a)))

b = Box()
pair = (b, poke(b))
reveal_type(pair[0].v)

c = Box()
items = [c, poke(c)]
reveal_type(c.v)
for it in [c]:
    pass

d = Box()


def ret():
    return d


def both():
    r = ret()
    poke(d)
    return r.v


reveal_type(both())

e = Box()
reveal_type((e, poke(e))[0].v)
reveal_type(e.v + str(poke(e))) if False else None
f = Box()
reveal_type({"k": f, "j": poke(f)}["k"].v)
