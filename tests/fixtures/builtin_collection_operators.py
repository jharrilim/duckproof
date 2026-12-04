# A builtin collection passed where the parameter's syntax needs a method its class lacks.
from typing import List, Set, Tuple


# Subscripting requires `__getitem__`, which a set lacks.
def first(seq):
    return seq[0]


first({1, 2})
first(frozenset([1]))
first([1, 2])
first((1, 2))
first("ab")
first({0: "zero"})


# Assigning to an item requires `__setitem__`; only a list and a dict have it.
def put(table):
    table[0] = 1


put((1, 2))
put("ab")
put({1})
put([0])
put({})


# Deleting an item requires `__delitem__`.
def drop(table):
    del table[0]


drop((1,))
drop("a")
drop({1})
drop([1])
drop({0: 1})


# Arithmetic with a number on the other side: a dict has none, a set only difference.
def add_one(n):
    return n + 1


add_one({1: 2})
add_one({1})


def take_one(n):
    return n - 1


take_one([1])
take_one("a")
take_one((1,))


def halve(n):
    return n / 2


halve([1])
halve({1: 2})


# A number on the left: the collection answers only with a reflected method of its own.
def one_plus(n):
    return 1 + n


one_plus([1])
one_plus("a")


def twice(n):
    return 2 * n


twice([1])
twice("ab")
twice((1,))
twice({1})


def negate(n):
    return -n


negate("a")
negate([1])
negate({})


# Every builtin collection is sized and can be looked through with `in`.
def size(items):
    return len(items)


size({1})
size({})
size("ab")


def has_one(items):
    return 1 in items


has_one({1})
has_one({1: 2})
has_one((1,))


# Ordering is not claimed: a dict orders on Python 2.
def small(n):
    return n < (1,)


small((0,))
small({})


# A value only declared to be a collection may be of a subclass that defines the method.
def load_rows() -> List[int]: ...
def load_tags() -> Set[str]: ...
def load_pair() -> Tuple[int, int]: ...


negate(load_rows())
first(load_tags())
negate(load_pair())
