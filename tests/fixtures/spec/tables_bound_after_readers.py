# Naming and binding (4.2.2): a function body looks a global name up when it runs, not when it is
# defined. Before the module binds the name the lookup raises `NameError`; after, it finds what
# the binding gave. A table the module binds once, after the functions that read it, to a display
# of literals, which nothing binds again or changes, is that display whenever a body can read it.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


def color(kind):
    try:
        return _COLORS[kind]
    except KeyError:
        return "no such kind"


def warning_color():
    try:
        return _COLORS["warnign"]
    except KeyError:
        return "misspelt"


class Reporter:
    def error_color(self):
        return _COLORS["error"]


def too_early():
    try:
        return color("error")
    except NameError:
        return "not bound yet"


reveal_type(too_early())  # expect: Literal["not bound yet"]

_COLORS = {"error": "red", "warning": "yellow"}

reveal_type(color("error"))  # expect: Literal["red"]
reveal_type(warning_color())  # expect: Literal["misspelt"]
reveal_type(Reporter().error_color())  # expect: Literal["red"]
