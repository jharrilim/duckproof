import contextlib
class R:
    def go(self):
        with contextlib.suppress(AttributeError): return self.titel
R().go()
