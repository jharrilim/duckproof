# A call through `self` in a class a metaclass makes. The metaclass may put something else in
# the method's place, so the method the class body defines is not certainly the one called;
# that is unusual, so a call it does not take is a warning. Found in peewee (`Model`). Where the
# metaclass is followed and is seen to leave the methods alone (it replaces only numbers), the
# call is an error.
class ModelBase(type):
    def __new__(cls, name, bases, attrs):
        for key, value in list(attrs.items()):
            if isinstance(value, int):
                attrs[key] = str(value)
        return super(ModelBase, cls).__new__(cls, name, bases, attrs)


class Model(metaclass=ModelBase):
    def save(self, force=False):
        return self.prepare(force, True)  # error: prepare takes 0 to 1 positional arguments

    def prepare(self, force=False):
        return force


# A subclass is made by the same metaclass.
class User(Model):
    def store(self):
        return self.save(1, 2)  # error: save takes 0 to 1 positional arguments


# The Python 2 spelling. What the class body holds under `__metaclass__` is a class, never one
# of the numbers the metaclass replaces, so it too leaves the methods alone (and Python 3 makes
# the class without it).
class Legacy(object):
    __metaclass__ = ModelBase

    def run(self):
        return self.step(1)  # error: step takes no arguments

    def step(self):
        return None


# With `__new__` too, or bases that are not listed, nothing is said.
class Made(metaclass=ModelBase):
    def __new__(cls, *args):
        return object.__new__(cls)

    def go(self):
        return self.stop(1)

    def stop(self):
        return None


def bases():
    return (object,)


class Unlisted(*bases(), metaclass=ModelBase):
    def go(self):
        return self.stop(1)

    def stop(self):
        return None


# A metaclass whose code names the method: it may well be what it puts in the method's place.
def wide(self, text, suffix):
    return text + suffix


class Replacing(type):
    def __new__(mcs, name, bases, namespace):
        namespace["render"] = wide
        return super().__new__(mcs, name, bases, namespace)


class Page(metaclass=Replacing):
    def render(self, text):
        return text

    def show(self):
        return self.render("a", "b")
