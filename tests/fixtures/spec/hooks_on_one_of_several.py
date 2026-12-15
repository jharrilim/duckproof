"""Reading, setting and deleting an attribute of what may be one of several objects, where the
class of one of them has code answer (data model 3.3.2, 3.3.2.2).

The code runs on the paths where it is that object, and on no others. Where it raises, a
handler around the statement starts from what it had done (8.4).
"""

import sys

unknown = getattr(sys, sys.argv[0], None)


class Log(object):
    ran = 0


class Data(object):
    def __get__(self, instance, owner=None):
        Log.ran = 1
        return 10

    def __set__(self, instance, value):
        Log.ran = value

    def __delete__(self, instance):
        Log.ran = 2


class Refuses(object):
    def __get__(self, instance, owner=None):
        Log.ran = 3
        raise AttributeError("cannot be read")

    def __set__(self, instance, value):
        Log.ran = 4
        raise AttributeError("cannot be set")

    def __delete__(self, instance):
        Log.ran = 5
        raise AttributeError("cannot be deleted")


class Described(object):
    x = Data()


class Refusing(object):
    x = Refuses()


class Property(object):
    @property
    def x(self):
        Log.ran = 6
        return 11

    @x.setter
    def x(self, value):
        Log.ran = value

    @x.deleter
    def x(self):
        Log.ran = 7


class Hooked(object):
    x = 12

    def __setattr__(self, name, value):
        Log.ran = value

    def __delattr__(self, name):
        Log.ran = 8


class Plain(object):
    x = 13


described = Described()
refusing = Refusing()
given = Property()
hooked = Hooked()
plain = Plain()

# Read.
reveal_type((described if unknown else plain).x)  # expect: int
reveal_type(Log.ran)  # expect: int

Log.ran = 0
reveal_type((given if unknown else plain).x)  # expect: int
reveal_type(Log.ran)  # expect: int

# Set.
Log.ran = 0
(described if unknown else plain).x = 20
reveal_type(Log.ran)  # expect: int

Log.ran = 0
(given if unknown else plain).x = 21
reveal_type(Log.ran)  # expect: int

Log.ran = 0
(hooked if unknown else plain).x = 22
reveal_type(Log.ran)  # expect: int

# Deleted.
Log.ran = 0
plain.x = 23
del (described if unknown else plain).x
reveal_type(Log.ran)  # expect: int

Log.ran = 0
del described.x
reveal_type(Log.ran)  # expect: Literal[2]

Log.ran = 0
plain.x = 24
del (hooked if unknown else plain).x
reveal_type(Log.ran)  # expect: int


# A handler starts from what the code that raised had done.
def read(thing):
    Log.ran = 0
    try:
        thing.x
    except AttributeError:
        return Log.ran
    return None


def put(thing):
    Log.ran = 0
    try:
        thing.x = 30
    except AttributeError:
        return Log.ran
    return None


reveal_type(read(refusing))  # expect: Literal[3]
reveal_type(put(refusing))  # expect: Literal[4]

Log.ran = 0
try:
    (plain if unknown else refusing).x
except AttributeError:
    reveal_type(Log.ran)  # expect: Literal[3]

# It ends the statement on that path only: what follows still runs on the others.
Log.ran = 0
(plain if not unknown else refusing).x = 31
reveal_type(Log.ran)  # expect: Literal[0]


# Asked for by name: `hasattr` and `getattr` read it, on each it may be.
class Answers(object):
    def __getattr__(self, name):
        Log.ran = 40
        return 41


answers = Answers()

Log.ran = 0
reveal_type(hasattr((given if unknown else plain), "x"))  # expect: Literal[True]
reveal_type(Log.ran)  # expect: int

Log.ran = 0
reveal_type(getattr((described if unknown else plain), "x", None))  # expect: int
reveal_type(Log.ran)  # expect: int

Log.ran = 0
(answers if unknown else plain).x
reveal_type(Log.ran)  # expect: int


# A property that a subclass hides on some paths only.
class Hides(Property):
    if unknown:
        x = 42


Log.ran = 0
reveal_type(Hides().x)  # expect: int
reveal_type(Log.ran)  # expect: int
