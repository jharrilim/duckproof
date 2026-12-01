# Answers one name of its own; asked for any other, it raises.
def __getattr__(name):
    if name == "version":
        return "1.0"
    raise AttributeError(name)
