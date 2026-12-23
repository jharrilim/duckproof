class Base:
    def __init__(self): self.tree = 1
class Mix:
    def go(self): return self.tree
def make(cls): return type("_" + cls.__name__, (cls, Base), {})
reg = {}; reg["a"] = Mix
make(reg["a"])().go()
