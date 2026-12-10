"""A module that answers names it does not have."""
real = "real"


def __getattr__(name):
    if name.startswith("_"):
        raise AttributeError(name)
    return "lazy " + name
