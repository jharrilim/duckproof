# A call through `self` in a class that code that is not followed has had hold of, or a
# subclass of it: that code may put something else in the method's place, but rarely does, so a
# call the method does not take is a warning. Taking it to be replaced said nothing at all: in
# peewee, a test handing `SqliteQueueDatabase` to a loader hid every such call in `Database`.
from unseen import loader


class Database(object):
    def is_closed(self):
        return True

    def __enter__(self):
        if self.is_closed(1):  # warning: is_closed takes no arguments
            return None
        return self

    def close(self):
        return self.is_closed()


class QueueDatabase(Database):
    pass


loader(QueueDatabase)


# A subclass made after the class is handed on is no different from one made before: hooks are
# not taken to come from the code that had hold of it. Found with peewee and its tests.
class ReconnectMixin(object):
    def execute_sql(self, sql):
        return sql


class ReconnectDatabase(ReconnectMixin, QueueDatabase):
    pass


class Registered(object):
    def run(self):
        return self.step(1, 2)  # warning: step takes 0 to 1 positional arguments

    def step(self, value=None):
        return value


loader(Registered)
