class M(type):
    def __bool__(cls):
        return False

    def __eq__(cls, other):
        return True

    def __hash__(cls):
        return 1


class C(metaclass=M):
    pass


reveal_type(not C)        # duckproof: Literal[False]   python: True
reveal_type(C == None)    # not known: the metaclass's `__eq__` (python: True)
r = 1
if not C:
    r = "s"
reveal_type(r)            # duckproof: Literal[1]       python: 's'
