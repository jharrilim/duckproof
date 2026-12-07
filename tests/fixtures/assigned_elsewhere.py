# `True` and `False` are each one object, so `x is False` narrows as `x is None` does: it holds of
# that object alone (`0 is False` does not). And an attribute a class does not define, but that
# the project assigns on something other than `self`, may be there: `getattr` with a default
# gives what those assignments give, when each gives a literal, or the default. Before, `is
# False` narrowed nothing, and such a `getattr` gave `Unknown` or the default: pwiz's
# `column.primary_key = False` made peewee's `getattr(meta, "primary_key", None)` unknown for
# every model.
import sys


class Field(object):
    pass


pk = Field() if len(sys.argv) > 1 else False
reveal_type(pk)
if pk is not False:
    reveal_type(pk)
if pk is False:
    reveal_type(pk)
else:
    reveal_type(pk)
count = 0 if len(sys.argv) > 2 else False
if count is False:
    reveal_type(count)


class Column(object):
    def __init__(self):
        self.primary_key = True


def demote(column):
    column.primary_key = False


class Meta:
    database = "db"


reveal_type(getattr(Meta, "primary_key", None))
reveal_type(getattr(Meta, "database", None))


def label(holder):
    holder.label = make_label()


def make_label():
    return "x"


reveal_type(getattr(Meta, "label", None))
