class R(dict):
    def __init__(self, **k):
        super().__init__(**k); self.__dict__ = self
    def go(self): return self.titel
R(titel=1).go()
