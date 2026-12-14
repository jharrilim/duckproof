# A registry that the models of the project fill as they are imported, as an app registry is.


class Registry(object):
    def __init__(self):
        self.models = {}

    def add(self, name, model):
        self.models[name] = model


REGISTRY = Registry()
