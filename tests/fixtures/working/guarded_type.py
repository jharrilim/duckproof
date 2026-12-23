# Reported all the same: called on such an object where the test is true, the read raises.
class R:
    def go(self):
        if isinstance(self, S): return self.titel
class S(R): pass
R().go()
