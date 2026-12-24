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


# Assigning and deleting ask for `__setitem__` and `__delitem__`, which a tuple, a string, a range
# and a set lack.
def puts_in_a_tuple():
    pair = (1, 2)
    pair[0] = 5


def puts_a_slice_in_a_string():
    text = "ab"
    text[0:1] = "c"


def deletes_from_a_tuple():
    pair = (1, 2)
    del pair[0]


def adds_to_the_list_in_a_tuple():
    pair = ([1], 2)
    pair[0] += [3]


# A slice of a list goes through what it is given, and with a step takes as many as it picks.
def fills_a_slice_with_a_number():
    row = [1, 2]
    row[0:1] = 5


def fills_every_other_with_too_few():
    row = [1, 2, 3, 4]
    row[::2] = ["a"]


def fills_with_a_step_of_zero():
    row = [1, 2]
    row[::0] = [3]


def fills_as_many():
    row = [1, 2, 3, 4]
    row[::2] = ["a", "b"]
    row[1:1] = ()
    return row
