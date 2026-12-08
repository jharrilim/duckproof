# `setattr(obj, name, value)` with a name that may be `None` (or a number): that raises
# `TypeError`, so where the path goes on the name is one of the strings. Before, the class was
# taken to be given attributes under names not known, and everything it holds was in doubt:
# peewee's metaclass binds the primary key under `pk_name`, which is `"id"` or `None`, and every
# model with a `Meta` lost its fields.
import sys


class Model(object):
    kept = "k"


def bind(model, name, value):
    setattr(model, name, value)


name = "id" if len(sys.argv) > 1 else None
if name is not None or len(sys.argv) > 5:
    bind(Model, name, 1)
reveal_type(Model.kept)
reveal_type(getattr(Model, "id", None))
