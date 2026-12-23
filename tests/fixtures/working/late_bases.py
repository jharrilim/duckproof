class Base:
    def __init__(self): self.tree = 1
class Dummy: pass
class Mix(Dummy):
    def go(self): return self.tree
Mix.__bases__ = (Base,)
Mix().go()
