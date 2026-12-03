# What a constructor sets that left the object unknown, though it is an ordinary assignment:
# `setattr` with the name written out, and a `__dunder__` that only describes the object. Found
# in peewee's `Table`, which sets `self.__name__`.


class Named(object):
    def __init__(self, name):
        self.__name__ = name
        setattr(self, "label", name.upper())


reveal_type(Named("users"))
reveal_type(Named("users").label)
Named("users").lable                      # error: no attribute `lable`


# `__class__` changes what the object is: still not known.
class Shifting(object):
    def __init__(self, other):
        self.__class__ = other


reveal_type(Shifting(Named))
