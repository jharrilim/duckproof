# Membership tests, as the Python language reference defines them (6.10.2), with the value
# comparisons they rest on (6.10.1): `x in y` asks `y.__contains__(x)`, and without one goes
# through `y` (by `__iter__`, or else `__getitem__`), finding `x` where some item `e` is `x` or
# equals it. Builtin values compare by value (`1 == 1.0 == True`, a string only with a string,
# `None` only with `None`); objects by identity unless their class defines `__eq__`.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from unseen import unknown_flag

# --- A tuple or a list written out.
name = "INSTALLED_APPS"
reveal_type(name in ("MEDIA_URL", "STATIC_URL"))  # expect: Literal[False]
reveal_type("MEDIA_URL" in ("MEDIA_URL", "STATIC_URL"))  # expect: Literal[True]
items = ["a", "b"]
reveal_type("a" in items)  # expect: Literal[True]
reveal_type("z" in items)  # expect: Literal[False]
reveal_type("z" not in items)  # expect: Literal[True]
reveal_type("a" not in items)  # expect: Literal[False]

# --- A list built up: what it was given, item by item.
grown = []
grown.append("x")
grown.append("y")
reveal_type("x" in grown)  # expect: Literal[True]
reveal_type("z" in grown)  # expect: Literal[False]

# --- A list that is one of two: what both hold is found either way; what only one holds may
# or may not be; what neither holds is not.
some = ["a"] if unknown_flag else ["a", "b"]
reveal_type("a" in some)  # expect: Literal[True]
reveal_type("z" in some)  # expect: Literal[False]

# --- Equality of builtin values.
reveal_type(1 in (1.0, 2))  # expect: Literal[True]
reveal_type(True in (1,))  # expect: Literal[True]
reveal_type(0 in (False,))  # expect: Literal[True]
reveal_type("1" in (1,))  # expect: Literal[False]
reveal_type(None in (None,))  # expect: Literal[True]
reveal_type(None in (0, "", False))  # expect: Literal[False]
reveal_type((1, "a") in [(1, "a")])  # expect: Literal[True]
reveal_type((1, "a") in [(1, "b")])  # expect: Literal[False]


# --- Objects: the same one is found; another, of a class with no `__eq__`, is not; one of a
# class whose `__eq__` says so, is.
class Box(object):
    pass


class AlwaysEqual(object):
    def __eq__(self, other):
        return True


box = Box()
other = Box()
reveal_type(box in [box])  # expect: Literal[True]
reveal_type(box in [other])  # expect: Literal[False]
reveal_type(Box() in [AlwaysEqual()])  # expect: Literal[True]

# --- A string in a string; a key in a dict or its keys; a value in a set; a number in a range.
reveal_type("ab" in "cabd")  # expect: Literal[True]
reveal_type("a" in {"a": 1})  # expect: Literal[True]
reveal_type("z" in {"a": 1}.keys())  # expect: Literal[False]
reveal_type(2 in {1, 2})  # expect: Literal[True]
reveal_type(3 in {1, 2})  # expect: Literal[False]
reveal_type(3 in range(5))  # expect: Literal[True]
reveal_type(7 in range(0, 10, 2))  # expect: Literal[False]


# --- A class's `__contains__` answers; without one, what it gives as it is gone through.
class Bag(object):
    def __contains__(self, item):
        return item == "in bag"


class Seq(object):
    def __iter__(self):
        return iter(["s1", "s2"])


class Indexed(object):
    def __getitem__(self, index):
        if index < 2:
            return "i%d" % index
        raise IndexError(index)


reveal_type("in bag" in Bag())  # expect: Literal[True]
reveal_type("other" in Bag())  # expect: Literal[False]
reveal_type("s1" in Seq())  # expect: Literal[True]
reveal_type("s9" in Seq())  # expect: Literal[False]
reveal_type("i1" in Indexed())  # expect: Literal[True]

# --- A module's names, by `globals()`.
reveal_type("name" in globals())  # expect: Literal[True]
reveal_type("missing" in globals())  # expect: Literal[False]


# --- Classes: found where the class itself is there, as `type`'s identity says; a metaclass
# with no `__eq__` does not change that (6.10.1, 3.3.3.3).
class ModelBase(type):
    pass


class Model(metaclass=ModelBase):
    pass


class Article(Model):
    pass


bases = (Model,)
parents = [base for base in bases if isinstance(base, ModelBase)]
reveal_type(Article in parents)  # expect: Literal[False]
reveal_type(Model in parents)  # expect: Literal[True]
reveal_type(Article not in parents)  # expect: Literal[True]
reveal_type(Box in (Model, Article))  # expect: Literal[False]
reveal_type(Box in (Box, int))  # expect: Literal[True]
reveal_type(int in (Model,))  # expect: Literal[False]
reveal_type(Article in ("Article", 1, None))  # expect: Literal[False]
