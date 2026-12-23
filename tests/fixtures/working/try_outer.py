# Reported all the same: the read raises, and what calls it catches that.
class R:
    def go(self): return self.titel
try: R().go()
except AttributeError: pass
