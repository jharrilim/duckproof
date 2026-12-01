import registry


def make(name):
    def handler():
        return name.upper()
    return handler


for _name in ("alpha", "beta"):
    setattr(registry, _name, make(_name))
