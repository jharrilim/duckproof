# Fields, which give the class they are added to an `_meta`, as Django's do.


def contribute(cls, name):
    cls._meta = name
