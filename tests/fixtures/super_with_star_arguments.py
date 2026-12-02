# `super(C, self).__init__(*args, **kwargs)`: a call with `*` or `**` arguments is not
# modelled, so what it reads is taken to be handed to code that is not followed. The class
# named in `super(C, self)` is not: it only says where to start looking for the method. Taking
# it to be handed on made the class, and every class inheriting from it, unknown, and calls
# through `self` in them went unchecked. Found in peewee (`_HashableSource`, `AutoField`).
class Node(object):
    def __init__(self, *args, **kwargs):
        self.args = args


class Source(Node):
    def __init__(self, *args, **kwargs):
        super(Source, self).__init__(*args, **kwargs)
        self.alias = None


class Query(Source):
    def where(self, *expressions):
        return self.add(expressions, "and", 3)  # error: add takes 2 positional arguments

    def add(self, expressions, conjunction):
        return expressions
