# A metaclass given through a helper, as `six.with_metaclass` gives one (django's `Model`),
# and one that keeps `super().__new__` in a variable before calling it (django's
# `ModelBase`), are followed. `with_metaclass` makes a base with `type.__new__(metaclass, ...)`
# whose metaclass hands the making to the real one, `meta(name, bases, d)`: the class is the
# same class, made by `meta`. Each class the helper makes is its own, for each metaclass.
def with_metaclass(meta, *bases):
    class metaclass(meta):
        def __new__(cls, name, this_bases, d):
            return meta(name, bases, d)

    return type.__new__(metaclass, "temporary_class", (), {})


class Registry(type):
    def __new__(cls, name, bases, attrs):
        super_new = super(Registry, cls).__new__
        return super_new(cls, name, bases, attrs)


class Checked(type):
    def __new__(cls, name, bases, attrs):
        return super(Checked, cls).__new__(cls, name, bases, attrs)


class Base(with_metaclass(Registry)):
    x = 1


class Other(with_metaclass(Checked)):
    z = 3


class Child(Base):
    y = 2


reveal_type(type(Base))  # type[Registry]
reveal_type(type(Other))  # type[Checked]
reveal_type(isinstance(Child, Registry))  # Literal[True]
reveal_type(Child.x)  # Literal[1]
reveal_type(Child.y)  # Literal[2]
reveal_type(Other.z)  # Literal[3]


# A class whose base is not known at all may be a subclass of any class: what it sets is
# not said to be set by none (django's `OLMap(self.widget)`, which sets `params`).
class Widget(with_metaclass(Registry)):
    def render(self):
        return self.params


class Admin:
    widget = Widget

    def get_widget(self):
        class Configured(self.widget):
            params = {"zoom": 4}

        return Configured


# `hasattr` true of a class that lacks the attribute, where only code not seen could have
# given it (the project assigns `_meta` on other objects): on that path, the class is not
# known (django's `ModelBase.__new__` asks this of `Model`).
class Options:
    def contribute_to_class(self, cls):
        cls._meta = self


def exceptions_of(parents):
    return [parent.DoesNotExist for parent in parents if hasattr(parent, "_meta")]


reveal_type(exceptions_of([Base]))  # list[Never]
