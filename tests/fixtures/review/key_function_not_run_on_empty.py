# `sorted`, `list.sort`, `min` and `max` call `key` once per element, so never for an empty
# iterable.
def order(rows, ref):
    return sorted(rows, key=lambda r: ref.rank)


def order_in_place(rows, ref):
    rows.sort(key=lambda r: ref.rank)
    return rows


def highest(items, x):
    return max(items, key=lambda i: x.name, default=0)


def first_char(x, s):
    for ch in s:
        return x.name
    return "empty"


reveal_type(order([], None))
reveal_type(order_in_place([], None))
reveal_type(highest([], None))
reveal_type(first_char(None, ""))
