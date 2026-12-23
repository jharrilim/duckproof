class R:
    def __init__(self):
        me = self
        def f(): me.titel = 1
        f()
    def go(self): return self.titel
R().go()
