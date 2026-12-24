# An attribute is looked up on the object, its class and those it inherits from, and where none has it
# reading it raises `AttributeError` (3.3.2). A value is worked out before it is assigned (7.2), and
# `x += 1` reads `x` first (7.2.1). So what a method reads before it sets it, it does not set on an
# object that has none; and where that is so wherever it is set, no object ever has one.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
class Table:
    def __init__(self):
        self.rows_ = None
        self.reads = 0

    def rows(self):
        if self._rows is None:
            self._rows = [1]
        return self._rows

    def shown(self):
        return str(self._rows)

    def read(self):
        self.raeds += 1

    def longest(self):
        self.width = max(self.width, 3)

    def taken(self, **options):
        self.title_ = options.pop("title", None)
        return self.title

    def count(self):
        self.reads += 1
        return self.reads


def outcome(call):
    try:
        return call()
    except AttributeError:
        return "raised"


table = Table()

rows = outcome(table.rows)
reveal_type(rows)  # expect: Literal["raised"]

shown = outcome(table.shown)
reveal_type(shown)  # expect: Literal["raised"]

read = outcome(table.read)
reveal_type(read)  # expect: Literal["raised"]

longest = outcome(table.longest)
reveal_type(longest)  # expect: Literal["raised"]

count = outcome(table.count)
reveal_type(count)  # expect: Literal[1]

taken = outcome(table.taken)
reveal_type(taken)  # expect: Literal["raised"]
