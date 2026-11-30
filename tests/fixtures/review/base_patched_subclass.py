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

first(Sub())               # pycheck: error duck-constraint     python: fine
reveal_type(Sub().extra)   # pycheck: error missing-attribute   python: 1
reveal_type(Sub()())       # pycheck: error not-callable        python: 1
for x in Sub():            # pycheck: error not-iterable        python: fine
    pass
