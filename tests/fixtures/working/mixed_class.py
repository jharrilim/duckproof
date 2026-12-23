class Base:
    def __init__(self): self.tree = 1
class Mix:
    def go(self): return self.tree
def make(cls):
    class Made(cls, Base): pass
    return Made
reg = {}; reg["a"] = Mix
make(reg["a"])().go()
