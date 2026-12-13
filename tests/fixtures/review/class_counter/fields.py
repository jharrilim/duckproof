# A class that counts what it makes on itself, in a method that may run at any time
# (`Field.creation_counter += 1` in django's `Field.__init__`, which runs where code not
# followed makes a field), still holds a plain number under the name: writing the same name
# on an object of it goes on the object, as nothing written on the class could be a data
# descriptor to take the write. Writing on the class a value that may be one (`Guarded.slot`)
# still leaves what a write on its objects does not known.
class Counted:
    created = 0

    def __init__(self, n):
        self.created = Counted.created
        Counted.created += 1
        self.n = n


class Guard:
    def __get__(self, obj, owner=None):
        return 0

    def __set__(self, obj, value):
        pass


class Guarded:
    slot = 0

    def __init__(self, n):
        self.slot = n
        self.n = n


def guard():
    Guarded.slot = Guard()


import json


def describe(value):
    return Counted(value).n + Guarded(value).n


# Handed to code that is not followed, which may make objects of either class at any time:
# what each writes on its class is then never known. So may `guard` run, which gives
# `Guarded` a data descriptor: only once it may have run is that not known.
json.dumps({}, default=describe)
json.dumps({}, default=lambda value: guard())
DEFAULT = Counted(0)
