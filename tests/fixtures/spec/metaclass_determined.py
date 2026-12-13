# The metaclass a class statement picks (3.3.3.3): the one `metaclass=` names, or else the
# most derived of its bases' metaclasses, `type` where there is none; and what `type(x)` with
# one argument gives, `x.__class__` (the builtin `type`): for a class its metaclass, for a
# value its class. A base list naming a value that is `type`, however it was worked out, makes
# a metaclass.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import abc
import enum
import json
import unittest


class Plain(object):
    pass


class Child(Plain):
    pass


class Bare:
    pass


class Meta(type):
    pass


class WithMeta(metaclass=Meta):
    pass


class Mixed(Plain, WithMeta):
    pass


class Test(unittest.TestCase):
    pass


class Abstract(abc.ABC):
    pass


class Color(enum.Enum):
    RED = 1


class Decoder(json.JSONDecoder):
    pass


# A class of the project, its metaclass `type`, or one of the project's.
reveal_type(type(Plain) is type)  # expect: Literal[True]
reveal_type(type(Child) is type)  # expect: Literal[True]
reveal_type(type(Bare) is type)  # expect: Literal[True]
reveal_type(Plain.__class__ is type)  # expect: Literal[True]
reveal_type(type(Meta) is type)  # expect: Literal[True]
reveal_type(type(WithMeta) is Meta)  # expect: Literal[True]
# The most derived of the bases' metaclasses.
reveal_type(type(Mixed) is Meta)  # expect: Literal[True]

# A class of the standard library, and one of the project's built on it.
reveal_type(type(unittest.TestCase) is type)  # expect: Literal[True]
reveal_type(type(Test) is type)  # expect: Literal[True]
reveal_type(type(Decoder) is type)  # expect: Literal[True]
reveal_type(type(Abstract) is abc.ABCMeta)  # expect: Literal[True]
reveal_type(type(Color) is enum.EnumMeta)  # expect: Literal[True]
reveal_type(type(type(Abstract)) is type)  # expect: Literal[True]

# A value: its class.
reveal_type(type(1) is int)  # expect: Literal[True]
reveal_type(type("a") is str)  # expect: Literal[True]
reveal_type((1).__class__ is int)  # expect: Literal[True]
reveal_type(type(Plain()) is Plain)  # expect: Literal[True]


# Two metaclasses neither derived from the other: the class statement raises `TypeError`.
class Other(type):
    pass


class OtherMade(metaclass=Other):
    pass


try:

    class Clash(WithMeta, OtherMade):
        pass

    clashed = False
except TypeError:
    clashed = True
reveal_type(clashed)  # expect: Literal[True]


# A metaclass whose base is `type`, worked out rather than written: its methods run where a
# class it makes is made, and what its body binds, its classes have.
Base = type
made = []


class FromAlias(Base):
    def __new__(cls, name, bases, attrs):
        made.append(name)
        return super(FromAlias, cls).__new__(cls, name, bases, attrs)


class ByAlias(metaclass=FromAlias):
    pass


reveal_type(made)  # expect: list[str]
reveal_type(made[0])  # expect: Literal["ByAlias"]


class TestCaseMeta(type(unittest.TestCase)):
    browsers = ()
    browser = None

    def __new__(cls, name, bases, attrs):
        test_class = super(TestCaseMeta, cls).__new__(cls, name, bases, attrs)
        if test_class.browser or not test_class.browsers:
            return test_class
        return None


class Browsing(unittest.TestCase, metaclass=TestCaseMeta):
    def test_page(self):
        pass


reveal_type(TestCaseMeta.browsers)  # expect: tuple[()]
reveal_type(Browsing.browsers)  # expect: tuple[()]
reveal_type(type(Browsing) is TestCaseMeta)  # expect: Literal[True]
