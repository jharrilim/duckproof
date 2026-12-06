# What peewee does when a model has a foreign key: the field is told the model it points at,
# and gives that model an accessor back, under a name it holds (`setattr(self.rel_model,
# self.backref, ...)`). Before, three things each lost the model it points at, and with it every
# model made after: the name and the class held on the field were not looked at, so the call
# was taken as code not followed, handed the class; a class defining `__getattr__` was not
# known to be of the classes it inherits from; and a class was not known not to be a `str`.


class Related(object):
    def __init__(self, model, backref):
        # `'self'` for a model that points at itself.
        self.is_self = isinstance(model, str) and model == "self"
        self.rel_model = model
        self.backref = backref

    def __getattr__(self, attr):
        if attr.startswith("__"):
            raise AttributeError(attr)
        return getattr(self.rel_model, attr)

    def bind(self, model):
        if self.is_self:
            self.rel_model = model
        setattr(self.rel_model, self.backref, Accessor(self))


class Composite(object):
    pass


class Accessor(object):
    def __init__(self, field):
        self.field = field


class Post(object):
    key = "id"


class Note(object):
    pass


field = Related(Post, "notes")
reveal_type(field.is_self)
reveal_type(isinstance(field, Composite))
reveal_type(isinstance(Post, str))
field.bind(Note)
reveal_type(Post.notes)
reveal_type(Post.key)


# Read through a class, a descriptor gives what its `__get__` gives for no object, as for one
# set on the class afterwards: peewee's `classmethod_only` and the accessors of its fields.
# Before, the class's read gave the descriptor itself, which is not callable.
class class_only(object):
    def __init__(self, function):
        self.function = function

    def __get__(self, instance, owner=None):
        if instance is not None:
            raise TypeError("only on the class")
        return lambda: self.function(owner)


class Model(object):
    @class_only
    def delete(cls):
        return cls


reveal_type(Model.delete())
