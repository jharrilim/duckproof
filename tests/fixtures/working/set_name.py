class D:
    def __set_name__(self, owner, name): setattr(owner, name + "_x", 1)
class R:
    titel = D()
    def go(self): return self.titel_x
R().go()
