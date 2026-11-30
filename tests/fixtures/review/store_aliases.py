import sys

flag = len(sys.argv) > 5


class Box:
    def __init__(self, v=1):
        self.v = v


# one of two objects
a = Box()
b = Box()
x = a if flag else b
x.v = "s"
reveal_type(a.v)
reveal_type(b.v)
reveal_type(x.v)

# strong write after a summary was made
c = Box()
d = Box()
y = c if flag else d
c.v = "t"
reveal_type(y.v)

# objects made in a loop
made = []
for i in range(3):
    m = Box()
    m.v = i
    made.append(m)
last = made[0]
last.v = "changed"
reveal_type(m.v)
for each in made:
    reveal_type(each.v)

# self reference
class Node:
    def __init__(self):
        self.next = self
        self.v = 1


n = Node()
n.next.next.v = "s"
reveal_type(n.v)

# cycle of two
p = Node()
q = Node()
p.next = q
q.next = p
p.next.next.v = "pp"
reveal_type(p.v)
reveal_type(q.v)

# nested containers
inner = [1]
outer = [inner]
outer[0].append("s")
reveal_type(inner)
table = {"k": inner}
table["k"].append(2.5)
reveal_type(inner)
pair = (inner, Box())
pair[0].append(None)
pair[1].v = "tuple"
reveal_type(inner)
reveal_type(pair[1].v)
