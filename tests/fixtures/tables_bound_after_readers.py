# A table bound once, after the functions that read it, to a display of literals that nothing
# binds again or changes: whenever a body can read it, it is that display (4.2.2).


def warning_color():
    return _COLORS["warnign"]  # error: not a key


class Reporter:
    def error_color(self):
        return _COLORS["error"]  # fine


def grown():
    return _GROWN["late"]  # fine: the module adds it


def rebound():
    return _REBOUND["x"]  # fine: bound twice


_COLORS = {"error": "red", "warning": "yellow"}
_GROWN = {"a": 1}
_GROWN["late"] = 2
_REBOUND = {"a": 1}
_REBOUND = {"x": 1}
