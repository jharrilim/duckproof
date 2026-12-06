# Setting an attribute that the class holds an object under: Python hands the write to that
# object only if its class defines `__set__` or `__delete__` (a data descriptor). Otherwise the
# value goes on the instance, and reading it back gives the value itself, not what the class's
# object would give. Before, any object the class held under the name was taken to take the
# write, and the object written to was given up on: peewee's `Table` with its columns given
# (`self.c = _ExplicitColumn()`, under the class's `c = _DynamicColumn()`) was `Unknown`.


class Dynamic(object):
    def __get__(self, instance, owner=None):
        if instance is None:
            return self
        return "dynamic"


class Explicit(object):
    __slots__ = ()

    def __get__(self, instance, owner=None):
        if instance is not None:
            raise AttributeError("explicit")
        return self


class Table(object):
    c = Dynamic()

    def __init__(self, name, columns=None):
        self.name = name
        if columns is not None:
            self.c = Explicit()


dynamic = Table("a")
reveal_type(dynamic.c)
explicit = Table("b", ["id"])
reveal_type(explicit)
reveal_type(explicit.name)
reveal_type(explicit.c)


# A data descriptor takes the write: what `__set__` does is followed.
class Stored(object):
    def __get__(self, instance, owner=None):
        if instance is None:
            return self
        return instance.__dict__.get("_stored", "unset")

    def __set__(self, instance, value):
        instance.__dict__["_stored"] = value


class Holder(object):
    value = Stored()

    def __init__(self):
        self.value = "set"


reveal_type(Holder().value)


# So does one with only `__delete__`: setting the attribute raises.
class Deleting(object):
    def __get__(self, instance, owner=None):
        return "deleting"

    def __delete__(self, instance):
        pass


class Guarded(object):
    value = Deleting()


guarded = Guarded()
try:
    guarded.value = "set"
except AttributeError:
    pass
reveal_type(guarded.value)
