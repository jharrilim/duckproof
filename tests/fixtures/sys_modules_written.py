# Setting something on a module read out of `sys.modules` under a name not written out may give
# any module any name, this one included: no table counts as bound once.
import sys


def configure(module_name, name, value):
    module = sys.modules[module_name]
    setattr(module, name, value)


def warning_color():
    return _COLORS["warnign"]  # fine: `_COLORS` may be given another value


_COLORS = {"error": "red", "warning": "yellow"}
