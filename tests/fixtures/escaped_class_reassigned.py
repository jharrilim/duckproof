# As `escaped_keeps_class.py`, in a project that assigns `__class__`: an object handed to code
# that is not followed may have been given another class, so it is not taken to be of any.


class Plain(object):
    pass


class Other(object):
    pass


def become_other(value):
    value.__class__ = Other


from unseen import register

held = Plain()
register(held)
reveal_type(isinstance(held, Plain))
