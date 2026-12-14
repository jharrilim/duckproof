# Creating the class object (3.3.3.6): the metaclass's `__new__` makes it, and one built on
# another metaclass calls that one's through `super(M, mcs).__new__(...)`, which is the
# `__new__` of the next class after `M` in `mcs`'s order (Library Reference, `super`): `type`'s
# only where no metaclass between them defines one. What that `__new__` puts in the namespace
# the class has.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


class Declarative(type):
    def __new__(mcs, name, bases, attrs):
        attrs["declared_fields"] = 1
        return super(Declarative, mcs).__new__(mcs, name, bases, attrs)


class FormMeta(Declarative):
    def __new__(mcs, name, bases, attrs):
        new_class = super(FormMeta, mcs).__new__(mcs, name, bases, attrs)
        new_class.made_by_form_meta = True
        return new_class


# --- One metaclass: its `super(...).__new__` is `type.__new__`.


class Declared(object, metaclass=Declarative):
    pass


reveal_type(Declared.declared_fields)  # expect: Literal[1]

# --- Two: `FormMeta`'s `super(...).__new__` is `Declarative.__new__`, which puts
# `declared_fields` in the namespace.


class Form(object, metaclass=FormMeta):
    pass


reveal_type(hasattr(Form, "declared_fields"))  # expect: Literal[True]
reveal_type(Form.declared_fields)  # expect: Literal[1]
reveal_type(Form.made_by_form_meta)  # expect: Literal[True]


# --- Two, the one between defining no `__new__`: `type.__new__` again.


class Helping(type):
    def helper(cls):
        return "helped"


class Leaf(Helping):
    def __new__(mcs, name, bases, attrs):
        attrs["tagged"] = "leaf"
        return super(Leaf, mcs).__new__(mcs, name, bases, attrs)


class Tagged(object, metaclass=Leaf):
    pass


reveal_type(Tagged.tagged)  # expect: Literal["leaf"]
reveal_type(Tagged.helper())  # expect: Literal["helped"]


# --- Two metaclasses as bases (django's widgets): the first one's `super(...).__new__` is
# the second's, which the first is no base of. An object made before the class statement is
# left as it was.


class Registry(object):
    def __init__(self):
        self.ready = False


registry = Registry()


class MediaMeta(type):
    def __new__(mcs, name, bases, attrs):
        new_class = super(MediaMeta, mcs).__new__(mcs, name, bases, attrs)
        new_class.media = "media"
        return new_class


class RenameMeta(type):
    def __new__(mcs, name, bases, attrs):
        new_class = super(RenameMeta, mcs).__new__(mcs, name, bases, attrs)
        new_class.renamed = True
        return new_class


class WidgetMeta(MediaMeta, RenameMeta):
    pass


class Widget(object, metaclass=WidgetMeta):
    pass


reveal_type(Widget.media)  # expect: Literal["media"]
reveal_type(Widget.renamed)  # expect: Literal[True]
reveal_type(registry.ready)  # expect: Literal[False]


# --- `super()` with no arguments in `__new__` is `super(M, mcs)`.


class Bare(Declarative):
    def __new__(mcs, name, bases, attrs):
        return super().__new__(mcs, name, bases, attrs)


class BareMade(object, metaclass=Bare):
    pass


reveal_type(BareMade.declared_fields)  # expect: Literal[1]


# --- A class written with `metaclass=` has the bases listed and no others (3.3.3.1): while
# its metaclass makes it, what it holds is known, as django's `RenameMethodsBase` reads it
# (`inspect.getmro`, `base.__dict__.get`), and what it lacks it lacks.
import inspect


def renamed(new_method):
    def wrapped(self):
        return new_method(self)

    return wrapped


class RenameMethods(type):
    renamed_methods = (("_has_changed", "has_changed"),)

    def __new__(cls, name, bases, attrs):
        new_class = super(RenameMethods, cls).__new__(cls, name, bases, attrs)
        for base in inspect.getmro(new_class):
            for old_name, new_name in cls.renamed_methods:
                old_method = base.__dict__.get(old_name)
                new_method = base.__dict__.get(new_name)
                if not old_method and new_method:
                    setattr(base, old_name, renamed(new_method))
        return new_class


class Changing(object, metaclass=RenameMethods):
    def has_changed(self):
        return True


reveal_type(hasattr(Changing, "_has_changed"))  # expect: Literal[True]
reveal_type(hasattr(Changing, "missing"))  # expect: Literal[False]
reveal_type(registry.ready)  # expect: Literal[False]
