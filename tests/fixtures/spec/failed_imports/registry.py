class Registry:
    ready = False
    runs = 0
    first = None
    made = None

    def check(self):
        if not self.ready:
            raise RuntimeError("not ready")


registry = Registry()


class Checked(type):
    """Makes a subclass only once the registry is ready, as django's `ModelBase` does."""

    def __new__(cls, name, bases, attrs):
        parents = [base for base in bases if isinstance(base, Checked)]
        if not parents:
            return super().__new__(cls, name, bases, attrs)
        registry.check()
        made = super().__new__(cls, name, bases, attrs)
        registry.made = made
        return made


class Refusing(type):
    """Refuses every subclass in `__init__`, after `__new__` made it."""

    def __init__(cls, name, bases, attrs):
        super().__init__(name, bases, attrs)
        if any(isinstance(base, Refusing) for base in bases):
            raise TypeError("refused")


class Picky(type):
    """Refuses a subclass whose name says it is bad."""

    def __new__(cls, name, bases, attrs):
        if name.startswith("Bad"):
            raise ValueError(name)
        return super().__new__(cls, name, bases, attrs)


class Model(metaclass=Checked):
    pass


class Refused(metaclass=Refusing):
    pass
