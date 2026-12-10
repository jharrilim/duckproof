# Code that reaches into `sys.modules`, in functions: a module it reads may be given
# attributes there, but only once one runs, and only by one that sets something on it.
import sys


def lookup(name):
    return sys.modules[name]


def mark(name):
    sys.modules[name].marked = True


class Settings:
    # Sets attributes on its own objects under names not written out: not on a module.
    def __init__(self, **options):
        for key, value in options.items():
            setattr(self, key, value)
