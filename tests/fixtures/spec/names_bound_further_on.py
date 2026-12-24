# 4.2.2 Resolution of names: a function looks a global name up when it runs, not where it is defined.
# What the module binds further on (a class, a function, an import) is there by then.


def make():
    made = Later("a")
    reveal_type(made.kind)  # expect: Literal["later"]
    reveal_type(made.given)  # expect: Literal["a"]
    return made


def lacks():
    try:
        Later("a").joined
        return "went on"
    except AttributeError:
        return "caught"


def refuses():
    try:
        Later("a", "b")
        return "went on"
    except TypeError:
        return "caught"


def of_a_module():
    try:
        js.dumpz
        return "went on"
    except AttributeError:
        return "caught"


def of_a_function():
    reveal_type(text())  # expect: Literal["text"]
    try:
        text().uper
        return "went on"
    except AttributeError:
        return "caught"


def too_early():
    try:
        return make().kind
    except NameError:
        return "not bound yet"


reveal_type(too_early())  # expect: Literal["not bound yet"]


class Later:
    kind = "later"

    def __init__(self, given):
        self.given = given


import json as js


def text():
    return "text"


reveal_type(too_early())  # expect: Literal["later"]
reveal_type(make().given)  # expect: Literal["a"]
reveal_type(lacks())  # expect: Literal["caught"]
reveal_type(refuses())  # expect: Literal["caught"]
reveal_type(of_a_module())  # expect: Literal["caught"]
reveal_type(of_a_function())  # expect: Literal["caught"]
