# Classes whose attributes are values a closure made, as django's fields have descriptions.
from makers import text


class Field(object):
    many = False


class Key(Field):
    many = True
    description = text("Key")

    def __init__(self, to):
        self.to = to
