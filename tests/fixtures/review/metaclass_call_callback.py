class Meta(type):
    def __call__(cls, a, b):
        return super().__call__()


class C(metaclass=Meta):
    def __init__(self):
        self.v = 1


def use(cb):
    return cb(1, 2)


use(C)
