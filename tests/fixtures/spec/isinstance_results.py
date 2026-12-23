# `isinstance(obj, cls)` (Library Reference, "Built-in Functions") answers from the class of the
# object, and through `__class__` (an object of no class of the project here sets it): what it
# answers for an object it answers again for the same object, under any name it is held by, and
# in any function it is passed to (Calls, 6.3.4: a parameter is bound to the argument object
# itself). A subclass's objects are objects of each class it inherits from. A class whose
# metaclass defines `__instancecheck__` answers as that method does, each time.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import pickle


class Field:
    pass


class ForeignKey(Field):
    pass


class Other:
    pass


class Meta(type):
    calls = 0

    def __instancecheck__(cls, obj):
        Meta.calls += 1
        return Meta.calls % 2 == 1


class Flaky(metaclass=Meta):
    pass


def is_fk(field):
    return isinstance(field, ForeignKey)


def is_field(field):
    return isinstance(field, Field)


def describe(field, targets=None):
    if isinstance(field, ForeignKey):
        return targets[field]
    return "plain"


# Objects the checker cannot see made: what `pickle.loads` makes is not followed.


def unseen(obj):
    return pickle.loads(pickle.dumps(obj))


plain = unseen(Field())
key = unseen(ForeignKey())
other = unseen(Other())

if not isinstance(plain, ForeignKey):
    reveal_type(isinstance(plain, ForeignKey))  # expect: Literal[False]
    reveal_type(is_fk(plain))  # expect: Literal[False]
    reveal_type(describe(plain))  # expect: Literal["plain"]
    same = plain
    reveal_type(isinstance(same, ForeignKey))  # expect: Literal[False]
    # Not an object of the subclass: whether of the base is not settled by that.
    reveal_type(isinstance(plain, Field))  # expect: Literal[True]

if isinstance(key, ForeignKey):
    reveal_type(isinstance(key, ForeignKey))  # expect: Literal[True]
    reveal_type(isinstance(key, Field))  # expect: Literal[True]
    reveal_type(is_field(key))  # expect: Literal[True]

if not isinstance(other, Field):
    reveal_type(isinstance(other, ForeignKey))  # expect: Literal[False]
    reveal_type(is_fk(other))  # expect: Literal[False]

if not isinstance(other, (Field, int)):
    reveal_type(isinstance(other, Field))  # expect: Literal[False]
    reveal_type(isinstance(other, ForeignKey))  # expect: Literal[False]

# Bound again: what was found of the object before is not of this one.
rebound = unseen(Field())
if not isinstance(rebound, ForeignKey):
    rebound = unseen(ForeignKey())
    reveal_type(isinstance(rebound, ForeignKey))  # expect: Literal[True]

# Each test of a class with `__instancecheck__` is asked of it again.
flaky = unseen(Other())
if isinstance(flaky, Flaky):
    reveal_type(isinstance(flaky, Flaky))  # expect: Literal[False]
