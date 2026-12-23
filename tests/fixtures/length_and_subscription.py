# `len()` and subscripts of values whose type has no `__len__` or `__getitem__`: Python raises
# `TypeError`.
TIMEOUT = None


def port_range(text):
    extremes = map(int, text.split("-"))
    if len(extremes) != 2:  # error: no length
        return None
    return extremes[0], extremes[1]  # error: not subscriptable


def first_timeout():
    return TIMEOUT[0]  # error


def first_tag(tags):
    return {tag.lower() for tag in tags}[0]  # error: a set


def guarded(seq):
    if hasattr(seq, "__getitem__"):
        return seq[0]  # fine
    return None


class Plain:
    pass


guarded(Plain())
alias = list[int]  # fine: a class
