def make():
    n = 0

    def change():
        nonlocal n
        n = "s"

    def get():
        return n

    return change, get


change, get = make()


def rec(depth):
    if depth == 0:
        change()
        return
    rec(depth - 1)


rec(10)
reveal_type(get())
