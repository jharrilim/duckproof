# What a parameter must define, from the syntax it is used with.
unknown_flag = len(__import__("sys").argv) > 5



class Plain:
    pass


class Seq:
    def __getitem__(self, index):
        return index


class Grid:
    def __getitem__(self, key):
        return 0

    def __setitem__(self, key, value):
        pass


class Money:
    def __init__(self, amount):
        self.amount = amount

    def __add__(self, other):
        return Money(self.amount + other)

    def __lt__(self, other):
        return self.amount < other


class Scale:
    def __rmul__(self, other):
        return other

    def __radd__(self, other):
        return other


# Subscripting requires `__getitem__`.
def first(seq):
    return seq[0]


reveal_type(first)
first([1, 2])
first("ab")
first({0: "zero"})
first(Seq())
first(Plain())
first(None)
first(5)
first(first)


# Assigning to an item requires `__setitem__`.
def put(table, key):
    table[key] = 1


reveal_type(put)
put({}, "k")
put(Grid(), "k")
put(Seq(), "k")
put(Plain(), "k")


# An operator with a number or string on the other side has to be answered by the parameter.
def add_one(n):
    return n + 1


reveal_type(add_one)
add_one(1)
add_one(1.5)
add_one(Money(1))
add_one(Plain())
add_one(None)


def double(n):
    return 2 * n


reveal_type(double)
double(3)
double("ab")
double([1])
double(Scale())
double(Money(1))
double(Plain())


def tag(text):
    return "<" + text


# A string on the left answers only for strings, and has no reflected method to require.
reveal_type(tag)
tag("a")
tag(Scale())


# With two parameters either one may answer, so neither is required to.
def combine(a, b):
    return a + b


reveal_type(combine)
combine(1, 2)
combine(1, Scale())
combine(Money(1), 2)


# `+=` may be answered by `__iadd__`.
def grow(total):
    total += 1
    return total


reveal_type(grow)
grow(1)


# Ordering is not something every object supports, though every object has `__lt__`.
def small(n):
    return n < 10


reveal_type(small)
small(1)
small(Money(1))
small(Plain())
small(None)


def big(n):
    return 10 < n


reveal_type(big)
big(11)
big(Money(1))


# Equality is always answered.
def same(a):
    return a == 1


reveal_type(same)
same(Plain())


def negate(n):
    return -n


reveal_type(negate)
negate(1)
negate(Plain())


# Used on only some paths, or after a check, it is not required.
def maybe_first(seq, flag):
    if flag:
        return seq[0]
    return None


reveal_type(maybe_first)
maybe_first(Plain(), False)


def guarded(seq):
    if hasattr(seq, "__getitem__"):
        return seq[0]
    return None


reveal_type(guarded)
guarded(Plain())


def none_or_first(seq):
    if seq is None:
        return None
    return seq[0]


reveal_type(none_or_first)
none_or_first(None)
none_or_first(Plain())


# What each element must define.
def firsts(rows):
    return [row[0] for row in rows]


reveal_type(firsts)
firsts([[1], [2]])
firsts([Plain()])


# Passed on: the callee's requirement becomes the caller's.
def outer(thing):
    return first(thing)


reveal_type(outer)
outer(Plain())


class Sized:
    def __len__(self):
        return 3


# `len` requires `__len__`.
def size(items):
    return len(items)


reveal_type(size)
size([1])
size("ab")
size(Sized())
size(Plain())
size(5)
size(None)


# A use that `None` could not have survived shows the value is not `None` from there on.
maybe = Seq() if unknown_flag else None
maybe[0]
reveal_type(maybe)
first(maybe)
