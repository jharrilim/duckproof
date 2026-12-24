# What a `frozenset` is asked to do that only a `set` does.
ALLOWED = frozenset(["a", "b"])


def allow(name):
    ALLOWED.add(name)


def allow_in(names, name):
    names.update([name])


allow_in({"a"}, "c")
allow_in(ALLOWED, "c")


def first(names):
    return names.pop()


first({"a"})
first(frozenset(["a"]))


def tag(names):
    if isinstance(names, set):
        return "set"
    return None


tag({"a"}).upper()
tag(ALLOWED).upper()
