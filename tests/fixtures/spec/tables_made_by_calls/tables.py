class Names(dict):
    def __getattr__(self, name):
        try:
            return self[name]
        except KeyError:
            raise AttributeError(name)


class Given(dict):
    def __getattr__(self, name):
        raise AttributeError(name)


OPS = Names(EQ="=", LT="<")
FILLED = Names(EQ="=")
KEPT = dict(a=1)
GIVEN = Given(a=1)


def filled():
    return FILLED.LT


def given():
    return GIVEN.shown
