# `sys.modules` holds each module under the name it was imported by (5.3.1): a lookup under a
# name written out that is no module of the project reaches none of the project's modules, so
# their tables bound once stay known (pytest's `sys.modules["unittest"]`). Nor does reading
# every module out of it and putting them back (pytester's snapshot), which sets nothing on any.
import sys

unittest = sys.modules.get("unittest")
json = sys.modules["json"] if "json" in sys.modules else None


def restore(saved):
    sys.modules.clear()
    sys.modules.update(saved)


def snapshot():
    return {name: module for name, module in sys.modules.items()}


def warning_color():
    return _COLORS["warnign"]  # error: not a key


_COLORS = {"error": "red", "warning": "yellow"}
