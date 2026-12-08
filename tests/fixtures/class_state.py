# What a class holds is followed as what an object holds is: an object its body stores, and what
# is assigned on it afterwards, on the path the assignment is on. Peewee keeps a model's
# database in `class Meta: database = db`, and its metaclass sets `cls._meta`.
import sys


class Database(object):
    def __init__(self, name):
        self.name = name
        self.connected = False

    def connect(self):
        self.connected = True
        return self.name


db = Database("main")


class Meta(object):
    database = db


reveal_type(db.name)
reveal_type(Meta.database.connect())
reveal_type(db.connected)


class Model(object):
    def save(self):
        return self._meta.database.connect()


Model._meta = Meta
reveal_type(Model().save())


# Assigned on one path only: what that path gave it, or what the class had.
class Flags(object):
    mode = "fast"


if len(sys.argv) > 1:
    Flags.mode = "slow"
reveal_type(Flags.mode)


# Assigned in a call that is followed: on the path the call is on.
class Registry(object):
    default = None

    @classmethod
    def configure(cls, value):
        cls.default = value


Registry.configure(db)
reveal_type(Registry.default)


# Assigned by a function that code not followed holds, and may run at any time: not known,
# from then on.
class Cache(object):
    size = 1


def resize():
    Cache.size = "big"


Cache.size = 2
reveal_type(Cache.size)
sys.exitfunc = resize
reveal_type(Cache.size)
Cache.size = 3
reveal_type(Cache.size)
