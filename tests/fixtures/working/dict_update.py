class R:
    def go(self): return self.titel
r = R(); r.__dict__.update({"ti"+"tel": 1}); r.go()
