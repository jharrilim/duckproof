# Python 2: `__metaclass__` in the class body sets the metaclass.
class Registered(type):
    def __init__(cls, name, bases, ns):
        type.__init__(cls, name, bases, ns)
        cls.key = name.lower()


class Plugin(object):
    __metaclass__ = Registered


print Plugin().key


class Factory(type):
    def create(cls):
        return cls()


class Model(object):
    __metaclass__ = Factory


print Model.create()
