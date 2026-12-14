# A project function that ends up inside a value the checker holds as Unknown can still be
# called through it. Calling an Unknown value is treated as doing nothing, and the function
# was never marked as one that may run.
class Box:
    def __init__(self):
        self.v = 1


g1 = Box(); g2 = Box(); g3 = Box(); g4 = Box(); g5 = Box(); g6 = Box()


# 1. A default that is not a literal.
def set1():
    g1.v = "s"


def run(callback=set1):
    callback()


run()
reveal_type(g1.v)     # 's': a default is kept as the object now


class Setter:
    def go(self):
        g2.v = "s"


def run2(obj=Setter()):
    obj.go()


run2()
reveal_type(g2.v)     # 's': a default is kept as the object now


# 2. A table held in a class attribute.
def set3():
    g3.v = "s"


class Dispatcher:
    handlers = {"k": set3}

    def go(self, key):
        return self.handlers[key]()


Dispatcher().go("k")
reveal_type(g3.v)     # duckproof: Literal[1]   python: 's'


# 3. tuple(...) of a list, and a tuple repeated.
def set4():
    g4.v = "s"


def set5():
    g5.v = "s"


cbs4 = [set4]
tuple(cbs4)[0]()
reveal_type(g4.v)     # duckproof: Literal[1]   python: 's'

cbs5 = (set5,) * 2
cbs5[1]()
reveal_type(g5.v)     # duckproof: Literal[1]   python: 's'


# 4. Through __dict__.
def set6():
    g6.v = "s"


o = Box()
o.__dict__["cb"] = set6
o.cb()
reveal_type(g6.v)     # duckproof: Literal["s"]   python: 's'
