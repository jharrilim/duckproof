# A list or dict changed through a bound method taken as a value is no longer known empty.
def last_of(n):
    items = []
    add = items.append
    for i in range(n):
        add(i)
    for item in items:
        last = item
    return last


def last_got(n):
    items = []
    getattr(items, "append")(n)
    for item in items:
        last = item
    return last


def last_key(n):
    table = {}
    put = table.__setitem__
    put("k", n)
    for key in table:
        last = key
    return last


reveal_type(last_of(3))
reveal_type(last_got(3))
reveal_type(last_key(3))
