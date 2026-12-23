# Reported all the same: called on such an object where the test is true, the read raises.
class R:
    ready = False
    def go(self):
        if self.ready: return self.titel
R().go()
