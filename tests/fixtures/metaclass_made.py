# A metaclass of the project whose only base from outside the project is `type` is followed
# where the class statement calls it: what its `__new__` gives the class, the class has, and
# calling the class makes an object of it. Before, the class was made by code not followed, and
# nothing it was given was known: peewee's `Model._meta` above all.
import sys


class Options(object):
    def __init__(self, model, database=None):
        self.model = model
        self.database = database


class ModelBase(type):
    def __new__(cls, name, bases, attrs):
        # The base class itself is made as written.
        if not any(isinstance(b, ModelBase) for b in bases):
            return super(ModelBase, cls).__new__(cls, name, bases, attrs)
        meta = attrs.pop("Meta", None)
        cls = super(ModelBase, cls).__new__(cls, name, bases, attrs)
        cls._meta = Options(cls, getattr(meta, "database", None))
        return cls


class Model(metaclass=ModelBase):
    def save(self):
        return self._meta.database


class Database(object):
    def execute(self):
        return 1


db = Database()


class Note(Model):
    class Meta:
        database = db


reveal_type(type(Note))
reveal_type(isinstance(Note, ModelBase))
reveal_type(isinstance(Note, Database))
reveal_type(hasattr(Model, "_meta"))
reveal_type(Note._meta)
reveal_type(Note._meta.model)
reveal_type(Note().save())
Note().save(1)  # error: `save` takes no arguments


# A metaclass that sets attributes under names it works out from the namespace's keys: only
# `field_size` starts with `field_`, so it sets `size` to 3, in place of the method, and
# calling it raises (`int` is not callable).
class Registry(type):
    def __new__(mcs, name, bases, namespace):
        made = super().__new__(mcs, name, bases, namespace)
        for key in list(namespace):
            if key.startswith("field_"):
                setattr(made, key[6:], namespace[key])
        return made


class Record(metaclass=Registry):
    field_size = 3

    def size(self):
        return 1


reveal_type(Record.field_size)
reveal_type(Record().size())
Record().size(1)  # raises: `size` is 3


# A metaclass whose own methods run as Python sees fit: calling the class, testing it.
class Counted(type):
    def __call__(cls, *args):
        return 1

    def __bool__(cls):
        return False


class Widget(metaclass=Counted):
    pass


reveal_type(Widget())
reveal_type(bool(Widget))


# What a class's metaclass defines, the class has.
class Describing(type):
    def describe(cls):
        return 2


class Part(metaclass=Describing):
    pass


reveal_type(Part.describe())


# A class's `__dict__` cannot be written through: it is what the class holds.
class Plain(object):
    size = 1


reveal_type(Plain.__dict__["size"])

# An object's, only read, is what the object holds.
note = Options(Note, db)
reveal_type(sorted(note.__dict__))
for key, value in note.__dict__.items():
    reveal_type(key)
reveal_type(note.database)


# `del object.attr`: a property's deleter is called, and an attribute of the object's own goes.
class Cached(object):
    def __init__(self):
        self._table = None
        self.extra = 1

    @property
    def table(self):
        if self._table is None:
            self._table = "built"
        return self._table

    @table.deleter
    def table(self):
        self._table = None


cached = Cached()
reveal_type(cached.table)
del cached.table
reveal_type(cached._table)
del cached.extra
reveal_type(hasattr(cached, "extra"))


# `setattr(object, name, value)` under a name worked out: any attribute may be the one given
# the value.
class Settings(object):
    def __init__(self, **options):
        self.debug = False
        for key in options:
            setattr(self, key, options[key])


reveal_type(Settings().debug)
reveal_type(Settings(debug=True).debug)


# `**options` with keys that are not known: each parameter may be given one.
def connect(host="localhost", port=0):
    return host


chosen = {}
chosen[sys.argv[0]] = "remote"
reveal_type(connect(**chosen))
