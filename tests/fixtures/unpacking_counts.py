# Unpacking goes through the value, which must give as many items as there are targets (7.2):
# `ValueError` otherwise.
import os
from typing import Tuple


def size():
    return 1, 2, 3


def two_of_three():
    width, height = size()
    return width * height


def three_of_two(path):
    head, tail, more = os.path.split(path)
    return head


def takes_a_pair(pair):
    left, right = pair
    return left


takes_a_pair((1, 2))
takes_a_pair((1, 2, 3))


def in_a_loop():
    for name, value in [("a", 1), ("b", 2, 3)]:
        print(name, value)


def in_a_comprehension():
    return [name for name, value in [("a", 1, 2)]]


def nested():
    first, (second, third) = 1, (2,)
    return first


def too_few_for_a_starred_one():
    first, second, *rest = [1]
    return rest


# Resting on an annotation, which Python does not enforce.
def declared(point: Tuple[int, int]):
    x, y, z = point
    return x


# Whichever it is, it does not fit; and here one of them does.
def neither_fits(flag):
    pair = (1,) if flag else (1, 2, 3)
    left, right = pair
    return left


def one_fits(flag):
    pair = (1, 2) if flag else (1, 2, 3)
    left, right = pair
    return left


# Caught, by what catches it.
def caught():
    try:
        left, right = size()
    except ValueError:
        left = 0
    return left


def not_caught():
    try:
        left, right = size()
    except TypeError:
        left = 0
    return left
