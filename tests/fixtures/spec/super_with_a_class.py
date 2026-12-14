# `super(C, cls)` where the second argument is a class (Library Reference, `super`): what is
# searched is that class's own `__mro__`, from the class after `C`, and what is found is given
# as reading it through the class gives it (data model 3.3.2.3): a plain function as it is, a
# `classmethod` bound to `cls`, a `staticmethod`'s function, anything else as it is.
# `super()` with no arguments, in a classmethod, is `super(C, cls)`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import collections


class Base(object):
    label = "base"

    @classmethod
    def make(cls):
        return cls

    @staticmethod
    def double(x):
        return x * 2

    def plain(self):
        return "plain"


class Child(Base):
    label = "child"

    @classmethod
    def make(cls):
        return super(Child, cls).make()

    @classmethod
    def make_bare(cls):
        return super().make()

    @classmethod
    def doubled(cls):
        return super(Child, cls).double(4)

    @classmethod
    def plain_of(cls):
        return super(Child, cls).plain(None)

    @classmethod
    def label_after(cls):
        return super(Child, cls).label


class GrandChild(Child):
    pass


# --- A `classmethod` found after `Child` is bound to the class `super` was given.

reveal_type(Child.make())  # expect: type[Child]
reveal_type(Child.make_bare())  # expect: type[Child]
reveal_type(GrandChild.make())  # expect: type[GrandChild]

# --- A `staticmethod` gives its function, a plain function is as it is, and a value is as
# the base holds it.

reveal_type(Child.doubled())  # expect: Literal[8]
reveal_type(Child.plain_of())  # expect: Literal["plain"]
reveal_type(Child.label_after())  # expect: Literal["base"]
reveal_type(super(Child, Child).label)  # expect: Literal["base"]
reveal_type(super(GrandChild, GrandChild).label)  # expect: Literal["child"]

# --- Asking leaves the class as it was.

reveal_type(Child.label)  # expect: Literal["child"]
reveal_type(GrandChild.label)  # expect: Literal["child"]


# --- A base from the standard library: what it gives is not known here.


class Counted(collections.OrderedDict):
    @classmethod
    def keyed(cls):
        return super(Counted, cls).fromkeys("ab")


reveal_type(isinstance(Counted.keyed(), Counted))  # expect: Literal[True]
