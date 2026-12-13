# What `tuple(iterable)` makes, as the Python Library Reference defines it (Built-in Types,
# Sequence Types, `tuple`): a tuple whose items are the iterable's items, in the same order;
# `tuple()` is the empty tuple. Whatever the iterable is, the result is a tuple, so what a
# tuple does (`len`, `+`, truth, `isinstance`) is what it does.
#
# Each `# expect:` is what Python determines at that point, written as the checker writes
# types: the conformance test (tests/spec.rs) compares the checker's answer with it, and has
# Python confirm it.


class Field(object):
    tag = "field"


class Other(object):
    pass


reveal_type(tuple())  # expect: tuple[()]
reveal_type(tuple(()))  # expect: tuple[()]
reveal_type(tuple([]))  # expect: tuple[()]
reveal_type(tuple((1, "a")))  # expect: tuple[Literal[1], Literal["a"]]
reveal_type(tuple([Field, Other]))  # expect: tuple[type[Field], type[Other]]
reveal_type(tuple("ab"))  # expect: tuple[Literal["a"], Literal["b"]]

classes = [Field, Other]
reveal_type(tuple(classes))  # expect: tuple[type[Field], type[Other]]
reveal_type(len(tuple(classes)))  # expect: Literal[2]
reveal_type(isinstance(tuple(classes), tuple))  # expect: Literal[True]
reveal_type(tuple(classes) + (Field,))  # expect: tuple[type[Field], type[Other], type[Field]]

# A generator gives its items as `tuple` asks for them: none, where its test is false for
# every item, and then the tuple is empty, and false.
reveal_type(tuple(c for c in classes if hasattr(c, "missing")))  # expect: tuple[()]
reveal_type(bool(tuple(c for c in classes if hasattr(c, "missing"))))  # expect: Literal[False]
reveal_type(tuple(c for c in classes if hasattr(c, "missing")) or (Field,))  # expect: tuple[type[Field]]
reveal_type(tuple(c.tag for c in [Field] if hasattr(c, "tag")))  # expect: tuple[Literal["field"]]

# django's `subclass_exception` takes its bases so: the parents' exceptions, or a default.
parents = [Other]
bases = tuple(x.DoesNotExist for x in parents if hasattr(x, "_meta")) or (Field,)
reveal_type(bases)  # expect: tuple[type[Field]]
