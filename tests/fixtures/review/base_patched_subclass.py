# A class given a new attribute after creation is opaque, but its subclasses are not.
def first(p):
    return p[0]


class Base:
    pass


class Sub(Base):
    pass


Base.__getitem__ = lambda self, k: k
Base.__call__ = lambda self: 1
Base.__iter__ = lambda self: iter([1])
Base.extra = 1

first(Sub())               # duckproof: error duck-constraint     python: fine
reveal_type(Sub().extra)   # duckproof: error missing-attribute   python: 1
reveal_type(Sub()())       # duckproof: error not-callable        python: 1
for x in Sub():            # duckproof: error not-iterable        python: fine
    pass
