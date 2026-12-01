# PEP 695 (Python 3.12+) type parameters live in an annotation scope that the class body *and
# the functions nested in it* can see, and a `type` alias's own parameters are bound for its
# value, which is evaluated lazily, only when `__value__` is asked for. hir/src/names.rs binds
# a class's type parameters in the class scope (which methods cannot see), never binds a
# `type` statement's parameters, and reads the alias's value as if evaluated where written.
#
# was: error[name::undefined] at line 11 (`T`, twice), line 12 (`NotYetDefined`) and
#          line 21 (`T`).
# Python:  every statement runs; prints "Pair" and "T T".

type Pair[T] = tuple[T, T]
type Later = NotYetDefined           # never evaluated unless Later.__value__ is read
print(Pair.__name__)


class Box[T]:
    def __init__(self, item: T):
        self.item = item

    def kind(self):
        return T.__name__


def first[K](items: list[K]) -> K:
    return items[0]


print(Box(1).kind(), first([Box]).__type_params__[0].__name__)
