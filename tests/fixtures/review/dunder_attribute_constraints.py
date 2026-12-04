# Reading or calling a dunder attribute of a parameter by name.
class Plain:
    pass


class It:
    def __iter__(self):
        return iter([1])


# 1. `p.__iter__()` makes the requirement "p is callable with no arguments".
def walk(p):
    return p.__iter__()


walk([1])      # duckproof: error duck-constraint "it is not callable"   python: fine
walk((1,))     # same
walk("a")      # same
walk({1})      # same
walk({})       # same
walk(It())     # same


# 2. An ordering dunder called by name is required as if it were the operator; every object
#    (None included) has the method.
def lt(p):
    return p.__lt__(1)


lt(None)       # duckproof: error duck-constraint "does not define __lt__"   python: NotImplemented


def lt2(p):
    return p.__dict__, p.__lt__(1)


lt2(Plain())   # duckproof: error duck-constraint "does not define __lt__"   python: fine


# 3. A dunder read rules out the None that an earlier branch accepted.
def describe(p):
    if p is None:
        label = "none"
    else:
        label = p.name
    return label, p.__class__


describe(None)  # duckproof: error duck-constraint "None ... missing attribute name"   python: fine
