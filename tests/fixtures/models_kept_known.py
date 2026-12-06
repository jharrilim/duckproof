# What peewee does when it makes a model with a foreign key, and later puts its models in order
# to create their tables, each of which lost the field or the models before.
import collections


# A `defaultdict` calls what it was given for a key it does not hold, keeps what that gives,
# and hands it back: what is put in it then is in the dict, not handed to code not followed
# (peewee's `self.model_refs[rel].append(field)`).
class Field(object):
    def __hash__(self):
        return hash(id(self))

    def __eq__(self, other):
        return self is other

    # Asked only for what it does not have; `__hash__` and `__eq__` are looked up on the class.
    def __getattr__(self, attr):
        raise AttributeError(attr)


refs = collections.defaultdict(list)
field = Field()
refs["post"].append(field)
reveal_type(refs["post"])
reveal_type(field)
counts = collections.defaultdict(int)
reveal_type(counts["x"])

# Used as a dict key, an object whose class defines `__hash__`, `__eq__` and `__getattr__` is
# hashed by its own `__hash__`, followed, and is still what it was.
by_field = {}
by_field[field] = "Post"
reveal_type(by_field)
reveal_type(field)


# A method of one of a few dicts (or lists) is called on each, and what each gives is joined:
# peewee's `model._meta.refs.items()` for a model that is one of several.
class Meta(object):
    def __init__(self):
        self.refs = {}


class Post(object):
    _meta = Meta()


class Note(object):
    _meta = Meta()


Note._meta.refs[field] = Post
ordering = []
for model in sorted({Note, Post}, key=lambda m: m.__name__):
    for key, rel in model._meta.refs.items():
        ordering.append(rel)
    ordering.append(model)
reveal_type(ordering)
