# Copying an object (Library Reference, `copy`): `copy.copy(x)` calls `__copy__` of `x`'s
# class with `x`, and `copy.deepcopy(x)` calls `x.__deepcopy__(memo)` with the memo dict it
# keeps, where the class defines them: the copy is what the method gives. Without them the copy
# is a new object holding what `x` holds (copies of it, deep).
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
import copy


class Empty(object):
    pass


class Field(object):
    def __init__(self, name):
        self.name = name
        self.remote = None

    # As django's `Field.__copy__`: a new object of no class's own, made one of this class.
    def __copy__(self):
        obj = Empty()
        obj.__class__ = self.__class__
        obj.__dict__ = self.__dict__.copy()
        return obj

    # As django's `Field.__deepcopy__`: a shallow copy, kept in the memo.
    def __deepcopy__(self, memodict):
        obj = copy.copy(self)
        obj.copied = True
        memodict[id(self)] = obj
        return obj


field = Field("title")
shallow = copy.copy(field)
reveal_type(shallow.name)  # expect: Literal["title"]
reveal_type(shallow is field)  # expect: Literal[False]
reveal_type(hasattr(shallow, "copied"))  # expect: Literal[False]
reveal_type(type(shallow) is Field)  # expect: Literal[True]

deep = copy.deepcopy(field)
reveal_type(deep.name)  # expect: Literal["title"]
reveal_type(deep.copied)  # expect: Literal[True]
reveal_type(hasattr(field, "copied"))  # expect: Literal[False]


# A hook that gives the object itself, as an object that does not change does.
class Constant(object):
    value = 1

    def __copy__(self):
        return self

    def __deepcopy__(self, memo):
        return self


one = Constant()
reveal_type(copy.copy(one) is one)  # expect: Literal[True]
reveal_type(copy.deepcopy(one) is one)  # expect: Literal[True]


# What the memo starts as: empty.
class Seen(object):
    def __deepcopy__(self, memo):
        return len(memo)


reveal_type(copy.deepcopy(Seen()))  # expect: Literal[0]


# Held in a list copied deep: the hook is called for it, with the same memo.
class Part(object):
    def __init__(self):
        self.made = "original"

    def __deepcopy__(self, memo):
        other = Part()
        other.made = "copy"
        return other


parts = [Part()]
reveal_type(copy.deepcopy(parts)[0].made)  # expect: Literal["copy"]
reveal_type(copy.copy(parts)[0].made)  # expect: Literal["original"]


# `__copy__` alone: `deepcopy` does not call it.
class OnlyShallow(object):
    def __init__(self):
        self.how = "made"

    def __copy__(self):
        other = OnlyShallow()
        other.how = "copy"
        return other


only = OnlyShallow()
reveal_type(copy.copy(only).how)  # expect: Literal["copy"]
reveal_type(copy.deepcopy(only).how)  # expect: Literal["made"]


# A hook that raises: so does the copy.
class Refuses(object):
    def __copy__(self):
        raise TypeError("not copied")


try:
    copy.copy(Refuses())
    refused = False
except TypeError:
    refused = True
reveal_type(refused)  # expect: Literal[True]


# The memo, kept by the hook: `deepcopy` writes into it after (the copy under the object's
# `id`, and the object in a list under the memo's).
class Keeps(object):
    def __deepcopy__(self, memo):
        self.memo = memo
        return Keeps()


keeps = Keeps()
copy.deepcopy(keeps)
reveal_type(len(keeps.memo))  # expect: Literal[2]


# `__copy__` and `__deepcopy__` come first: `__reduce__` is asked only without them, as
# django's `Field` has all three.
class Reduces(object):
    def __init__(self):
        self.how = "made"

    def __reduce__(self):
        raise TypeError("not pickled")

    def __copy__(self):
        other = Reduces()
        other.how = "copy"
        return other

    def __deepcopy__(self, memo):
        other = Reduces()
        other.how = "deep"
        return other


reduces = Reduces()
reveal_type(copy.copy(reduces).how)  # expect: Literal["copy"]
reveal_type(copy.deepcopy(reduces).how)  # expect: Literal["deep"]
