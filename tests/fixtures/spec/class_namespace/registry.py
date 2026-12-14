# A metaclass that files each class it makes under the module it is defined in, as django's
# ModelBase does: it takes `__module__` out of the namespace and hands it on.

registered = {}


class Registering(type):
    def __new__(mcs, name, bases, attrs):
        module = attrs.pop("__module__")
        made = super().__new__(mcs, name, bases, dict(attrs, __module__=module))
        registered[(module, name)] = made
        return made
