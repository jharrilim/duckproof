# A nested function's `nonlocal` assignment binds the variable of the function around it.
def outer(items):
    def collect():
        nonlocal total
        total = sum(items)

    collect()
    return total
    total = 0


def outer_maybe(flag):
    if flag:
        value = 1

    def fix():
        nonlocal value
        value = 2

    fix()
    return value


reveal_type(outer([1, 2]))
reveal_type(outer_maybe(False))
