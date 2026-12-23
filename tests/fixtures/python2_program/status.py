# Parses as either, but is a module of a program another module of which is Python 2: on
# Python 2 `filter` and `map` give lists, which have a length and can be indexed.
import re


def changed(lines):
    lines = filter(lambda line: not re.search("^\\?\\?", line), lines)
    return len(lines) > 0  # fine on Python 2


def first_port(text):
    ports = map(int, text.split("-"))
    return ports[0]  # fine on Python 2


def squares():
    made = (n * n for n in range(3))
    return len(made)  # error: a generator has no length on either
