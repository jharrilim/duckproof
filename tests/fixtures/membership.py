# `in` and `not in`: the right side must be something `in` can look through. A class's own
# `__contains__` is asked; otherwise it is gone through as a loop goes through it.
class Box(object):
    def __contains__(self, item):
        return item == 1


class Seq(object):
    def __getitem__(self, index):
        if index > 2:
            raise IndexError(index)
        return index


class Plain(object):
    pass


def has(container):
    return 1 in container


reveal_type(has)  # (container: Protocol[__contains__]) -> bool
has(Box())
has(Seq())
has([1])
has((1, 2))
has({1: 2})
has(Plain())  # error: `in` cannot look through it
has(3)  # error: `in` cannot look through it


# Tested for `None` first: `None` is accepted.
def maybe(container):
    if container is None or "x" in container:
        return 1
    return 2


reveal_type(maybe)  # (container: None | Protocol[__contains__]) -> int
maybe(None)


def missing():
    return 1 in None  # error: `in` cannot look through `None`


# Only a string can be looked for in a string.
def digit_in_text():
    return 1 in "abc"  # error: `in` a string looks for a string


reveal_type("b" in "abc")  # Literal[True]
reveal_type("z" not in "abc")  # Literal[True]
