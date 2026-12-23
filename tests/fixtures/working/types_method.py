import types
class R:
    def go(self): return self.titel
class S: 
    def __init__(self): self.x = 1
s = types.SimpleNamespace(titel=1); R.go(s)
