# A metaclass that hands each attribute of a class body to `contribute_to_class`, as django's
# `ModelBase` does: the field names itself, asks `getattr(cls, self.attname, None)` and sets
# what it finds missing. `getattr` with a default is followed under a name held in a variable
# or attribute when the name is known (one or a few strings), as it is when written out;
# before, the class was handed to code not followed. `hasattr` of a builtin value is known
# from its stub, so `hasattr(value, "contribute_to_class")` rules out the body's `__qualname__`
# string (Python 3), which then is set on the class instead of being asked for the method.
import inspect


class Options(object):
    def __init__(self):
        self.fields = []

    def contribute_to_class(self, cls, name):
        cls._meta = self

    def add_field(self, field):
        self.fields.append(field)


class Field(object):
    def __init__(self, max_length=None):
        self.max_length = max_length

    def contribute_to_class(self, cls, name):
        self.name = name
        self.attname = name
        cls._meta.add_field(self)
        if not getattr(cls, self.attname, None):
            setattr(cls, self.attname, "deferred")


class ModelBase(type):
    def __new__(cls, name, bases, attrs):
        super_new = super(ModelBase, cls).__new__
        parents = [b for b in bases if isinstance(b, ModelBase)]
        if not parents:
            return super_new(cls, name, bases, attrs)
        module = attrs.pop("__module__")
        new_class = super_new(cls, name, bases, {"__module__": module})
        new_class.add_to_class("_meta", Options())
        for obj_name, obj in attrs.items():
            new_class.add_to_class(obj_name, obj)
        return new_class

    def add_to_class(cls, name, value):
        if not inspect.isclass(value) and hasattr(value, "contribute_to_class"):
            value.contribute_to_class(cls, name)
        else:
            setattr(cls, name, value)


class Model(metaclass=ModelBase):
    pass


class Article(Model):
    headline = Field(max_length=100)

    def __str__(self):
        return self.headline


reveal_type(Article._meta)  # Options
reveal_type(Article._meta.fields)  # list[Field]
reveal_type(Article.headline)  # Literal["deferred"]


class Box(object):
    size = 1


class Holder(object):
    def __init__(self):
        self.name = "size"


names = ["size", "colour"]
reveal_type(getattr(Box, Holder().name, None))  # Literal[1]
for name in names:
    reveal_type(getattr(Box, name, None))  # Literal[1] | None
reveal_type(Box.size)  # Literal[1]

for value in [Box(), "s", 3]:
    if hasattr(value, "size"):
        reveal_type(value)  # Box
