# `super()` that no class of the program answers reaches `object` (3.3.2, Library Reference,
# `super`), whose methods give what they are documented to (3.3.1): only `__init__` gives `None`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
class Lock:
    pass


class Counted(Lock):
    def __init__(self):
        self.made = super().__init__()
        self.count = 1

    def __repr__(self):
        plain = super().__repr__()
        return f"<{plain[1:-1]} {self.count}>"

    def __str__(self):
        return super().__str__().upper()

    def __hash__(self):
        return super().__hash__() + 1

    def __dir__(self):
        return [*super().__dir__(), "more"]


counted = Counted()
reveal_type(counted.made)  # expect: None

shown = repr(counted)
reveal_type(shown)  # expect: str

written = str(counted)
reveal_type(written)  # expect: str

number = hash(counted)
reveal_type(number)  # expect: int

names = "more" in counted.__dir__()
reveal_type(names)  # expect: Literal[True]
