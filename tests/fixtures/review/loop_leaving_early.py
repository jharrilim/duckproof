# A loop that may stop early, and `any` and `all`, need nothing of the elements after it stops.
class A:
    name = "a"


def first(items):
    for x in items:
        if x.name:
            return x


def any_name(items):
    return any(x.name for x in items)


def all_named(items):
    return all(x.name for x in items)


reveal_type(first([A(), None]))
reveal_type(any_name([A(), None]))
reveal_type(all_named([A(), None]))
