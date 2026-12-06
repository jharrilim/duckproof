# An object handed to code that is not followed may hold anything afterwards: that code may
# set any attribute on it. It is still of the class it was made as, since only assigning its
# `__class__` changes that, and nothing here does. So what Python asks of its class is still
# asked: `isinstance` is decided, and a `with` enters it through its class's `__enter__` and
# `__exit__`, which let what the body raises through. Before, such an object was taken to be of
# no class at all, and a `with` on it to be code that may swallow whatever the body raised, so
# the body's reports were dropped and what came after rested on every place it may have
# stopped. A function handed on with peewee's database escaped its module-level
# `__exception_wrapper__` that way, and every later `connect()` lost the database.
from unseen import register


class Wrapper(object):
    def __init__(self):
        self.entered = 0

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc_value, traceback):
        return None


class Database(object):
    def __init__(self):
        self.conn = None

    def connect(self):
        with WRAP:
            self.conn = "open"
        return True


WRAP = Wrapper()
register(WRAP)
reveal_type(WRAP.entered)
reveal_type(isinstance(WRAP, Wrapper))

with WRAP as entered:
    reveal_type(entered)
    state = "inside"
reveal_type(state)

db = Database()
db.connect()
reveal_type(db)
reveal_type(db.conn)
