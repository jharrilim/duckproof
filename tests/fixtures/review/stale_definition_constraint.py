# A parameter's requirement is worked out when the function is defined, from what mutable
# outer state (a list, an instance, a class attribute, a builtin name) held at that moment.
# Changing that state before the call does not change the requirement.
class Plain:
    pass


class R:
    def __radd__(self, other):
        return 1


class Box:
    def __init__(self, v):
        self.v = v


def need_x(o):
    return o.x


def need_nothing(o):
    return 1


K = [1]
def f1(p):
    return p + K[0]
K[0] = R()
f1(Plain())            # duckproof: error duck-constraint (__add__)   python: fine

cfg = Box(1)
def f2(p):
    return p + cfg.v
cfg.v = R()
f2(Plain())            # duckproof: error duck-constraint (__add__)   python: fine

class Cfg:
    step = 1
def f3(p):
    return p + Cfg.step
Cfg.step = R()
f3(Plain())            # duckproof: error duck-constraint (__add__)   python: fine

table = [need_x]
def f4(p):
    return table[0](p)
table[0] = need_nothing
f4(Plain())            # duckproof: error duck-constraint (x)         python: fine

class H:
    handler = need_x
def f5(p):
    return H.handler(p)
H.handler = need_nothing
f5(Plain())            # duckproof: error duck-constraint (x)         python: fine

def f6(p):
    return len(p)
len = lambda o: 0
f6(Plain())            # duckproof: error duck-constraint (__len__)   python: fine

class Mode:
    strict = True
def f7(p):
    if not Mode.strict:
        return 0
    return p[0]
Mode.strict = False
f7(Plain())            # duckproof: error duck-constraint (__getitem__)   python: returns 0
