# `NotImplementedError` in a method says that a subclass is to write it (exceptions.html), and stops no
# one from making an object of a class that has not: all its other methods run on it, and find what its
# classes and `__init__` give and no more (3.3.2).
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
class Store:
    def tables(self):
        raise NotImplementedError

    def sequences(self):
        raise NotImplementedError


class Files(Store):
    def __init__(self):
        self.names = []

    def tables(self):
        return self.naems

    def count(self):
        return len(self.names)


def outcome(call):
    try:
        return call()
    except AttributeError:
        return "raised"
    except NotImplementedError:
        return "not written"


files = Files()

tables = outcome(files.tables)
reveal_type(tables)  # expect: Literal["raised"]

sequences = outcome(files.sequences)
reveal_type(sequences)  # expect: Literal["not written"]

count = outcome(files.count)
reveal_type(count)  # expect: Literal[0]
