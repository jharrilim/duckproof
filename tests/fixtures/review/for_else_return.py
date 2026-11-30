# The `else` of a loop is not modelled; a `return` in it is not seen as a way out,
# so what follows the loop is required on every path.
class Plain:
    pass


def find(p, items):
    for it in items:
        if it == 1:
            break
    else:
        return None
    return p[0]


find(Plain(), [])   # pycheck: error duck-constraint (__getitem__)   python: returns None
