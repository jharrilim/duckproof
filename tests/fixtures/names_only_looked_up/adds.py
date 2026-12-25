# Adds builtins under the names its callers write out.
import builtins


def add_builtins(first=None, **names):
    for name, value in names.items():
        setattr(builtins, name, value)


def look_up(name):
    return builtins.__dict__[name] if name in builtins.__dict__ else None
