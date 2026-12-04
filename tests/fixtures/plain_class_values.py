# A class attribute whose value is not known may be a descriptor: reading or setting it through
# an object may run code that changes the object, which is then forgotten. Not when the class
# body only names a value that was there already (`server_version = __sqlite_version__`, as
# peewee's `SqliteDatabase` has it): that is not something made for the class.
from unseen import cached, version


class Database(object):
    server_version = version

    def __init__(self, name):
        self.name = name
        self.newer = self.server_version >= (3, 30)
        self.server_version = (3, 40)


db = Database("main")
reveal_type(db.name)
reveal_type(db.server_version)


# A value the class body makes by calling something may well be a descriptor.
class Cached(object):
    total = cached(len)

    def __init__(self, items):
        self.items = items
        self.count = self.total


reveal_type(Cached([1]).items)


# Named in the class body, but bound otherwise too: not only what was there already.
class Twice(object):
    value = version
    for value in (cached,):
        pass

    def __init__(self, name):
        self.name = name
        self.seen = self.value


reveal_type(Twice("t").name)
