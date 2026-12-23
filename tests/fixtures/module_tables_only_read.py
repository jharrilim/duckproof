# A module-level table bound once to a display, that the program only reads from, holds what it
# was made with whenever a function body runs: a key it lacks is missing there, checked on its own.
_COLORS = {"failed": "red", "warnings": "yellow"}


def color_of_warnings():
    return _COLORS["warnigns"]  # error: missing key


class Report:
    def markup(self, lines):
        for line in lines:
            print({_COLORS["warnings"]: True}, line)  # fine


# Not known when a body runs: each of these may hold the key by then.
_SEEN = {"a": 1}
_CACHE = {"x": 1}
_HANDED = {"x": 1}
_SWAPPED = {"x": 1}


def note(key):
    _SEEN[key] = 2


def seen_b():
    return _SEEN["b"]  # fine: `note` may have run


def fill():
    _CACHE.update(y=2)


def cached_y():
    return _CACHE["y"]  # fine


def change(mapping):
    mapping["z"] = 3


def handed_z():
    change(_HANDED)
    return _HANDED["z"]  # fine


def swap():
    global _SWAPPED
    _SWAPPED = {"v": 5}


def swapped_v():
    return _SWAPPED["v"]  # fine
