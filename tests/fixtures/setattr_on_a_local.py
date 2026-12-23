# `setattr` with a name not written out, on a function's own parameter (argparse's
# `setattr(namespace, self.dest, values)`): a module reaches it only where one was handed in,
# so the module's tables bound once stay known. Nor on a name only `import` binds to a module
# that is not the project's (pytest's `setattr(sys, self.name, self.tmpfile)`).
import sys


class StoreAction:
    def __init__(self, dest):
        self.dest = dest

    def __call__(self, namespace, values):
        setattr(namespace, self.dest, values)


class Capture:
    def __init__(self, name):
        self.name = name

    def start(self, stream):
        setattr(sys, self.name, stream)


def color_for(kind):
    return _COLORS["warnign"]  # error: not a key


_COLORS = {"error": "red", "warning": "yellow"}
