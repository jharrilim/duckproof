# What the checker can tell exactly about values a program makes as it goes: the items of a
# tuple, one by one; sets of strings written out; `True` and `False` as the one object each is.
import copy


class Field(object):
    def bind(self, name):
        self.name = name


# A loop over a tuple runs its body for each item in turn.
total = 0
for step in (1, 2, 3):
    total = total + step
reveal_type(total)

# `x is False`: only `False` is.
pk = Field()
reveal_type(pk is not False)
reveal_type(pk is True)
reveal_type(isinstance(Field.bind, Field))

# A set of strings written out holds those strings, and no others.
options = set(["database", "schema", "indexes"])
reveal_type("fields" in options)
extra = set({"temporary": True}.keys())
both = options | extra
reveal_type("temporary" in both)
reveal_type("fields" in both)
reveal_type(6 | 3)

# Looking for a key in a dict compares it with the keys, not the values.
held = {"a": Field()}
reveal_type("b" in held)
reveal_type(None in {})


# A class `type(name, bases, namespace)` makes: a subclass of its base, holding the namespace.
class Missing(object):
    pass


NotFound = type("NotFound", (Missing,), {"__module__": __name__, "code": 404})
reveal_type(NotFound.code)
reveal_type(isinstance(NotFound, Field))


# A metaclass of the project's has the values its body gives it.
class Registry(type):
    names = set(["a", "b"])


reveal_type(Registry.names)

# A copy of an object holds what the original does, and is an object of its own.
original = Field()
original.bind("id")
duplicate = copy.deepcopy(original)
reveal_type(duplicate.name)
duplicate.bind("other")
reveal_type(original.name)


# A class's name, and a string written out in other case.
reveal_type(Missing.__name__.lower())
reveal_type("Model".upper())

# A list whose items are known, unpacked: each name its own item.
first, second = [Missing, Field]
reveal_type(first)
reveal_type(second)


# `type(name, bases, namespace)` with a base a metaclass of the project's makes: that metaclass
# makes the class, as a class statement would.
class Registering(type):
    def __new__(mcs, name, bases, namespace):
        made = super(Registering, mcs).__new__(mcs, name, bases, namespace)
        made.registered = name
        return made


class Plugin(metaclass=Registering):
    pass


Extra = type("Extra", (Plugin,), {"size": 2})
reveal_type(Extra.registered)
reveal_type(Extra.size)


# Assigning through a data descriptor of the project's runs its `__set__`; a `__dunder__` name
# Python gives no meaning on an object is an attribute like any other.
class Column(object):
    def __init__(self, name):
        self.name = name

    def __get__(self, instance, owner=None):
        if instance is None:
            return self
        return instance.__data__.get(self.name)

    def __set__(self, instance, value):
        instance.__data__[self.name] = value


class Row(object):
    size = Column("size")

    def __init__(self, **values):
        self.__data__ = {}
        for key in values:
            setattr(self, key, values[key])


row = Row(size=3)
reveal_type(row.__data__)
reveal_type(row.size)
