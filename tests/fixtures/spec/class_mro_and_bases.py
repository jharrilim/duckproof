# A class's `__bases__` and `__mro__` (data model 3.2, "Custom classes"), and `type.mro()`
# (Library Reference, `class.mro`): the bases a class was made with, and the order
# `type.mro()` worked out for it when it was made, which attributes are found in. Calling
# `mro()` again gives a new list of the same classes, and changes nothing. A metaclass may
# define its own `mro`; assigning `__bases__` works the order out again. `inspect.getmro(cls)`
# (Library Reference, `inspect`) is `cls.__mro__`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import inspect


class Plain(object):
    pass


class Sub(Plain):
    pass


reveal_type(Plain.__bases__)  # expect: tuple[stub[builtins.object]]
reveal_type(Plain.__mro__)  # expect: tuple[type[Plain], stub[builtins.object]]
reveal_type(Sub.__bases__)  # expect: tuple[type[Plain]]
reveal_type(Sub.__mro__)  # expect: tuple[type[Sub], type[Plain], stub[builtins.object]]
reveal_type(Sub.__mro__[1] is Plain)  # expect: Literal[True]
reveal_type(Sub.mro())  # expect: list[type[Sub] | type[Plain] | stub[builtins.object]]
reveal_type(type.mro(Sub))  # expect: list[type[Sub] | type[Plain] | stub[builtins.object]]


# --- Several bases: the order C3 linearization gives (3.3.3.1).


class Left(Plain):
    pass


class Right(Plain):
    pass


class Both(Left, Right):
    pass


reveal_type(Both.__bases__)  # expect: tuple[type[Left], type[Right]]
reveal_type(Both.__mro__)  # expect: tuple[type[Both], type[Left], type[Right], type[Plain], stub[builtins.object]]


# --- A metaclass of the project that leaves `mro` to `type`: the same, and asking leaves
# the class, and what its metaclass gives it, as they were.


class Meta(type):
    def helper(cls):
        return 1


class Base(metaclass=Meta):
    kind = "base"


class Derived(Base):
    pass


reveal_type(Derived.helper())  # expect: Literal[1]
reveal_type(Derived.__bases__)  # expect: tuple[type[Base]]
reveal_type(Derived.mro())  # expect: list[type[Derived] | type[Base] | stub[builtins.object]]
for base in Derived.mro():
    pass
reveal_type(Derived.helper())  # expect: Literal[1]
reveal_type(Derived.kind)  # expect: Literal["base"]


# --- A metaclass that defines `mro`: the order is what it gives, which is not followed here.


class Reordered(type):
    def mro(cls):
        return [cls, object]


class Short(Plain, metaclass=Reordered):
    pass


reveal_type(Short.__mro__)  # expect: tuple[type[Short], stub[builtins.object]]
reveal_type(Short.__bases__)  # expect: tuple[type[Plain]]


# --- A base from outside the project: what it inherits is the standard library's.


class Failure(Exception):
    pass


reveal_type(len(Failure.__mro__))  # expect: Literal[4]


# --- `__bases__` assigned: the order is worked out again from the new bases.


class Other(object):
    pass


class Moved(Plain):
    pass


Moved.__bases__ = (Other,)
reveal_type(Moved.__mro__)  # expect: tuple[type[Moved], type[Other], stub[builtins.object]]


# --- `inspect.getmro(cls)`: the same tuple, where it is known.

reveal_type(inspect.getmro(Sub))  # expect: tuple[type[Sub], type[Plain], stub[builtins.object]]
reveal_type(inspect.getmro(Sub)[1] is Plain)  # expect: Literal[True]
reveal_type(inspect.getmro(Both))  # expect: tuple[type[Both], type[Left], type[Right], type[Plain], stub[builtins.object]]
reveal_type(inspect.getmro(Derived))  # expect: tuple[type[Derived], type[Base], stub[builtins.object]]
reveal_type(Derived.helper())  # expect: Literal[1]
reveal_type(inspect.getmro(Short))  # expect: tuple[type[Short], stub[builtins.object]]
reveal_type(len(inspect.getmro(Failure)))  # expect: Literal[4]
