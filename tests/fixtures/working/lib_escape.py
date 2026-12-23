import unittest.mock
class R:
    def go(self): return self.titel
with unittest.mock.patch.object(R, "titel", 1, create=True): R().go()
