# Assigning on a subclass an attribute that a base defines does not hide the base's value.
class Base:
    v = 1

    def m(self):
        return 1

    def __len__(self):
        return 0


class Sub(Base):
    pass


Sub.v = "s"
Sub.m = lambda self: "s"
Sub.__bool__ = lambda self: True

reveal_type(Sub().v)     # duckproof: Literal[1]   python: 's'
reveal_type(Sub().m())   # duckproof: Literal[1]   python: 's'
r = 1
if Sub():
    r = "s"
reveal_type(r)           # duckproof: Literal[1]   python: 's'
