# A method the checker calls on its own (here `__getattr__`, for a read) that a limit stops is
# taken from its summary, as a call written out is: the object it was handed is not forgotten.
import os


class Loop(object):
    def __init__(self):
        self.label = "loop"

    def __getattr__(self, name):
        # On some path, reads another missing attribute: `__getattr__` again, and then again
        # handed the same, which a limit stops.
        if os.environ.get("LOOP"):
            return self.missing
        return None


loop = Loop()
value = loop.other
reveal_type(loop.label)


# Every object has its class, whatever its `__getattr__` answers for: reading `__class__` does
# not run it.
class Proxy(object):
    def __init__(self):
        self.name = "proxy"

    def __getattr__(self, attr):
        return 1

    def clone(self):
        made = self.__class__.__new__(self.__class__)
        made.__dict__ = self.__dict__.copy()
        return made


proxy = Proxy()
reveal_type(proxy.__class__)
copied = proxy.clone()
reveal_type(copied)
reveal_type(copied.name)
reveal_type(proxy.name)
