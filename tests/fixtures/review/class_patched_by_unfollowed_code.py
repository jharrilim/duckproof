# A class that code the checker does not follow gets hold of keeps the values of the
# attributes it already had (only attributes it lacks become Unknown).
import unittest.mock


class C1:
    v = 1

    def m(self):
        return 1


setattr(C1, "v", "s")
setattr(C1, "m", lambda self: "s")
reveal_type(C1().v)      # duckproof: Literal[1]   python: 's'
reveal_type(C1().m())    # duckproof: Literal[1]   python: 's'


class C2:
    def m(self):
        return 1


unittest.mock.patch.object(C2, "m", lambda self: "s").start()
reveal_type(C2().m())    # duckproof: Literal[1]   python: 's'


class C3:
    def __init__(self):
        pass


def new_init(self, a):
    pass


setattr(C3, "__init__", new_init)
C3(1)                    # duckproof: error type::arity   python: fine


class C4:
    w = 1

    @classmethod
    def configure(cls):
        cls.w = "s"


C4.configure()
reveal_type(C4().w)      # duckproof: Literal[1]   python: 's'
