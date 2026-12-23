class Box:
    def __init__(self, v):
        self.v = v
from unseen import unknown_flag  # code the checker cannot see

# A nested function sees the names of the function around it, not the module's.
label = 1


def outer():
    label = "enclosing"

    def inner():
        return label

    return inner()


reveal_type(outer())


# It still does after that function has returned.
def make_adder(n):
    def add(x):
        return x + n

    return add


add_two = make_adder(2)
reveal_type(add_two(3))


# It sees the value at the time of the call, not of its definition.
def late():
    def get():
        return value

    value = "assigned later"
    return get()


reveal_type(late())


# `nonlocal` and `global` assign in the scope they name.
def counter():
    count = 0

    def bump():
        nonlocal count
        count = count + 1

    bump()
    bump()
    return count


reveal_type(counter())

total = 0


def add_to_total(n):
    global total
    total = total + n


reveal_type(total)
add_to_total(5)
reveal_type(total)

# A class body's names are not visible from its methods.
kind = "module"


class Shape:
    kind = "class"

    def describe(self):
        return kind


reveal_type(Shape().describe())

# Two names for one object: a change through either is seen through both.
a = Box(1)
b = a
b.v = "changed"
reveal_type(a.v)


def set_v(box, value):
    box.v = value


set_v(a, 2.5)
reveal_type(a.v)
reveal_type(b.v)

boxes = [Box(1)]
boxes[0].v = "through the list"
reveal_type(boxes[0].v)

# When it is not known which object is changed, each candidate may or may not be.
first = Box(1)
second = Box(2)
either = first if unknown_flag else second
either.v = "x"
reveal_type(either.v)
reveal_type(first.v)

# `:=` binds, including inside an expression that is not modelled.
if (n := 10) > 5:
    reveal_type(n)
m = 1
text = f"{(m := 'walrus')}"
reveal_type(m)

# Defining a function does not run it, and its body does not assume the variables around it
# will still hold what they hold now: here a function may bind `limit` again.
limit = None


def set_limit(value):
    global limit
    limit = value


def over(item):
    if limit is None:
        return False
    return item.size > limit


reveal_type(over)
reveal_type(limit)


# An object that refers to itself: the reference back is not followed.
class Node:
    def __init__(self):
        self.me = self
        self.callback = self.handle
        self.children = [self]

    def handle(self):
        return 1


node = Node()
reveal_type(node.me)
reveal_type(node.callback)
reveal_type(node.children)
loop = [1]
loop.append(loop)
reveal_type(loop)
