# `setattr` with a name not written out, on a name of the module (which may hold a module):
# any module may be given any name, so no table counts as bound once.
import importlib

settings = importlib.import_module("setattr_on_a_module_name")


def configure(name, value):
    setattr(settings, name, value)


def color_for(kind):
    return _COLORS["warnign"]  # fine: `_COLORS` may be given another value


_COLORS = {"error": "red", "warning": "yellow"}
