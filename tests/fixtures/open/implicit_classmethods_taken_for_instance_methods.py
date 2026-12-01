# In `__init_subclass__`, `__class_getitem__` and `__new__` the first parameter is the class, not
# an instance (Python makes them class/static methods without a decorator). `cls.method(...)`
# there is a plain function call, but it is checked as a call bound to an instance.
class Model:
    def describe(self, verbose):
        return (type(self).__name__, verbose)

    def __init_subclass__(cls, **kwargs):
        cls.summary = cls.describe(cls, True)      # pycheck: error[type::arity] `describe` takes 1 positional argument(s) but 2 were given.  Python: fine

    def __class_getitem__(cls, item):
        return cls.describe(cls, item)             # pycheck: error[type::arity].  Python: fine

    def __new__(cls, *args):
        cls.describe(cls, False)                   # pycheck: error[type::arity].  Python: fine
        return super().__new__(cls)


class User(Model):
    pass


print(User.summary, Model[3], Model())


# The same two methods called by name through the class: Python passes the class itself.
class Registry:
    def __init_subclass__(cls, tag=None, **kwargs):
        super().__init_subclass__(**kwargs)
        cls.tag = tag

    def __class_getitem__(cls, item):
        return cls


Registry.__init_subclass__(tag="root")     # pycheck: error[type::missing-argument] `__init_subclass__` is missing required argument(s): `cls`.  Python: fine
print(Registry.__class_getitem__(int))     # pycheck: error[type::missing-argument] `__class_getitem__` is missing required argument(s): `item`.  Python: fine
