"""Something that is not a class where Python needs one, or not an exception: each raises `TypeError`."""
import threading


class A:
    pass


class E(Exception):
    pass


def function():
    pass


isinstance(1, "int")
isinstance(1, function)
isinstance(A(), [int, str])
isinstance(1, {"a": 1})
isinstance(1, threading)
isinstance(1, A())
isinstance(1, (str, "int"))
isinstance(1, (str, (float, 5)))
issubclass(A(), A)
issubclass(1, (int, str))
issubclass("A", A)
issubclass(A, "A")


def string():
    raise "text"


def plain_class():
    raise A


def plain_object():
    raise A()


def builtin_class():
    raise int


def not_implemented():
    raise NotImplemented


def nothing():
    raise None


def pair():
    raise (E, "why")


try:
    raise E
except "E":
    pass
try:
    raise E
except [E, ValueError]:
    pass
try:
    raise E
except (ValueError, A):
    pass
try:
    raise E
except ((E,), ValueError):
    pass
try:
    raise E
except ValueError:
    pass
except A():
    pass


class OnFunction(function):
    pass


class OnModule(threading):
    pass


class OnText("A"):
    pass


class OnPair((A, E)):
    pass


class OneOfTwo(A, 5):
    pass


string()
plain_class()
plain_object()
builtin_class()
not_implemented()
nothing()
pair()
