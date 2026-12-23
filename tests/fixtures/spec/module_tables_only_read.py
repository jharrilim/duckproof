# A function body reads a module-level name when it runs (4.2.2), and a dict, list or set changes
# only through an operation applied to it (Built-in Types: "Mapping Types", "Mutable Sequence
# Types", "Set Types"). A name bound once to a display, that the program only ever reads from,
# therefore holds what it was made with whenever a body runs: the body, checked on its own, can
# know it. One that some code stores in, changes by a method, hands on, or binds again, may hold
# anything by then.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.

_COLORS = {"failed": "red", "warnings": "yellow"}
_MODES = {"none": 0xFF, "rle": 0x01}
_ORDER = ["low", "high"]
_KINDS = {"a", "b"}


def color(name):
    return _COLORS[name]


def first_color():
    reveal_type(_COLORS["warnings"])  # expect: Literal["yellow"]
    reveal_type(_COLORS.get("missing"))  # expect: None
    reveal_type("failed" in _COLORS)  # expect: Literal[True]
    reveal_type(len(_COLORS))  # expect: Literal[2]
    reveal_type([key for key in _COLORS])  # expect: list[str]
    return _MODES["rle"]


def order():
    reveal_type(_ORDER[0])  # expect: Literal["low"]
    reveal_type("c" in _KINDS)  # expect: Literal[False]
    return sorted(_ORDER)


# Stored in by some function: what it holds when another runs depends on what ran first.
_SEEN = {"a": 1}


def note(key):
    _SEEN[key] = 2


def seen_b():
    return "b" in _SEEN


# Changed by a method.
_CACHE = {"x": 1}


def fill():
    _CACHE.update(y=2)


def has_y():
    return "y" in _CACHE


# Handed to code that may change it.
_HANDED = {"x": 1}


def change(mapping):
    mapping["z"] = 3


def has_z():
    return "z" in _HANDED


# Bound to the same object under another name, which is changed.
_SHARED = {"x": 1}
_ALIAS = _SHARED


def add_w():
    _ALIAS["w"] = 4


def has_w():
    return "w" in _SHARED


# Bound again by a function, through `global`.
_SWAPPED = {"x": 1}


def swap():
    global _SWAPPED
    _SWAPPED = {"v": 5}


def has_v():
    return "v" in _SWAPPED


reveal_type(color("failed"))  # expect: Literal["red"]
reveal_type(first_color())  # expect: Literal[1]
reveal_type(order())  # expect: list[str]
note("b")
reveal_type(seen_b())  # expect: Literal[True]
fill()
reveal_type(has_y())  # expect: Literal[True]
change(_HANDED)
reveal_type(has_z())  # expect: Literal[True]
add_w()
reveal_type(has_w())  # expect: Literal[True]
swap()
reveal_type(has_v())  # expect: Literal[True]
