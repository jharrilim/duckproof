# What an `isinstance` test found of an object is found of it in a function it is passed to
# (peewee's `_build_stub`, whose `else` gives `_build_field` a field that is not a foreign key,
# with no `targets`).


class Field:
    pass


class ForeignKey(Field):
    pass


def build_args(field, targets=None):
    if isinstance(field, ForeignKey):
        return targets[field]  # fine: no foreign key is given without targets
    return "plain"


def build_stub(fields):
    out = []
    for field in fields:
        if isinstance(field, ForeignKey):
            out.append("integer")
        else:
            out.append(build_args(field))
    return out


def build_key(field):
    if isinstance(field, ForeignKey):
        return build_args(field)  # error: no targets for a foreign key
    return None
