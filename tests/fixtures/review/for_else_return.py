# A `return` in the `else` of a loop is a way out, so what follows the loop is not required
# on every path. (The `else` was not modelled when this was found; it is now.)
class Plain:
    pass


def find(p, items):
    for it in items:
        if it == 1:
            break
    else:
        return None
    return p[0]


find(Plain(), [])   # duckproof: error duck-constraint (__getitem__)   python: returns None
