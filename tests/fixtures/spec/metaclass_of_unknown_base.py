# A class statement whose base is not known (3.3.3.3): its metaclass is the most derived of
# its bases' metaclasses, so which one it calls is not known either. Where it is one of the
# project's, the statement calls it once, with the new class: `__new__` and `__init__` run
# for that class, and may do anything they do to what they reach (record it, count it). They
# do not give the metaclass, or the classes it made before, anything else: those keep what
# they have, and a class made by it later is made as any other.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import os

registry = []


class Registered(type):
    made = 0

    def __new__(mcs, name, bases, namespace):
        cls = type.__new__(mcs, name, bases, namespace)
        cls.kind = name.lower()
        registry.append(name)
        mcs.made += 1
        return cls


class Model(metaclass=Registered):
    size = 1


class Plain(object):
    size = 2


class Factory(object):
    # The base is a parameter: the class statement in `make` is checked where it is defined,
    # without knowing which class it is, and run where it is called.
    def __init__(self, base=Model):
        self.base = base

    def make(self):
        class Made(self.base):
            extra = 3

        return Made


made = Factory().make()
either = Factory(Model if os.environ.get("PLAIN") is None else Plain).make()

# The metaclass and the classes it made before keep what they had.
reveal_type(Model.size)  # expect: Literal[1]
reveal_type(Model.kind)  # expect: Literal["model"]
reveal_type(Registered.__name__)  # expect: Literal["Registered"]
reveal_type(Plain.size)  # expect: Literal[2]


# A class it makes later is made as any other.
class Later(Model):
    pass


reveal_type(Later.kind)  # expect: Literal["later"]
reveal_type(Later.size)  # expect: Literal[1]

# What its `__new__` did for the class not known may have been done: not known.
reveal_type(Registered.made)  # expect: Literal[4]
reveal_type(len(registry))  # expect: Literal[4]

# The class made is whatever the metaclass not known made.
reveal_type(made.extra)  # expect: Literal[3]
reveal_type(made.kind)  # expect: Literal["made"]
reveal_type(either.extra)  # expect: Literal[3]
reveal_type(either.kind)  # expect: Literal["made"]
