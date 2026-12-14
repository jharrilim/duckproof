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
