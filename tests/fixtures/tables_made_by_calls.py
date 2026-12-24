# A module-level table is known in a function's body however it was made, when nothing changes it.
__all__ = ["LISTED", "OP"]


class attrdict(dict):
    def __getattr__(self, attr):
        try:
            return self[attr]
        except KeyError:
            raise AttributeError(attr)


class Counting(dict):
    def __getattr__(self, attr):
        return self.setdefault(attr, 0)


OP = attrdict(EQ="=", LIKE="LIKE")
LISTED = {"x": 1}
MADE = dict(x=1)
COUNTS = Counting(x=1)
CHANGED = attrdict(x=1)


def merged(source, overrides):
    result = source.copy()
    result.update(overrides)
    return result


def add(to):
    to["y"] = 2


class Database:
    operations = {}

    def __init__(self):
        self.operations = merged(OP, self.operations)


def misspelled():
    return OP.LIEK  # error


def fine():
    return OP.LIKE, COUNTS.y, CHANGED.y


def missing_key():
    return OP["LT"]  # error


def listed():
    return LISTED["y"]  # error


def made():
    return MADE["y"]  # error


class Paths:
    names = []

    def path(self, keys):
        return [key + self.names[0] for key in keys]

    def after_a_call_not_followed(self, run, keys):
        found = run(self.path(keys), *keys)
        return found, OP.LIEK  # error


add(CHANGED)


def many_lookups(rhs):
    ops = [OP.EQ, OP.LIKE, OP.EQ, OP.LIKE, OP.EQ, OP.LIKE, OP.EQ, OP.LIKE]
    return rhs, ops[0]


# Looking names up in the table takes nothing from what following a call may cost.
def follows(rhs: str):
    reveal_type(many_lookups(rhs))
