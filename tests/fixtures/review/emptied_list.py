class E:
    pass


def use_all(items):
    for item in items:
        item.x


a = [E()]
a *= 0
use_all(a)

b = [E()] * 0
use_all(b)

c = [E()]
c = c and []
use_all(c)
