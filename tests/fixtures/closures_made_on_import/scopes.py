# A module whose body makes closures, as peewee's `Context` does with `__scope_context__`:
# each `inner` closes over the `scope` its factory was given.
NORMAL = 1
VALUES = 4


def scope_context(scope):
    def inner(self):
        return scope

    return inner


class Context(object):
    normal = scope_context(NORMAL)
    values = scope_context(VALUES)
