# `while True` is left only by its `break`.
def first_over(n, limit):
    while True:
        if n > limit:
            found = n
            break
        n += 1
    return found


reveal_type(first_over(1, 3))
