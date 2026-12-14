# Calling a class (data model 3.3.1, `object.__new__` and `object.__init__`): `C(args)` calls
# `C.__new__(C, args)`, a static method found along the class's order; if what it gives is an
# instance of `C`, its `__init__` then runs with the same arguments, and otherwise the result
# is given as it is, with no `__init__`. In `__new__`, `object.__new__(cls)` and
# `super().__new__(cls)` make a bare object of `cls`, running nothing else.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


class Captured(object):
    def __new__(cls, *args, **kwargs):
        self = object.__new__(cls)
        self.given = (args, kwargs)
        return self

    def __init__(self, name, size=0):
        self.name = name
        self.size = size


made = Captured("box", size=2)
reveal_type(made.name)  # expect: Literal["box"]
reveal_type(made.size)  # expect: Literal[2]
reveal_type(made.given[0])  # expect: tuple[Literal["box"]]
reveal_type(made.given[1]["size"])  # expect: Literal[2]


class Through(object):
    def __new__(cls, name):
        return super().__new__(cls)

    def __init__(self, name):
        self.name = name


reveal_type(Through("t").name)  # expect: Literal["t"]


class Named(object):
    def __new__(cls, name):
        return super(Named, cls).__new__(cls)


reveal_type(type(Named("n")) is Named)  # expect: Literal[True]

# --- What `__new__` gives that is not an instance of the class: `__init__` does not run.


class Other(object):
    pass


class Elsewhere(object):
    def __new__(cls):
        return Other()

    def __init__(self):
        self.ran = True


got = Elsewhere()
reveal_type(type(got) is Other)  # expect: Literal[True]
reveal_type(hasattr(got, "ran"))  # expect: Literal[False]


class Counted(object):
    def __new__(cls):
        return 3


reveal_type(Counted())  # expect: Literal[3]

# --- `__new__` inherited: `cls` is the class called.


class Sub(Captured):
    pass


reveal_type(Sub("s").given[0])  # expect: tuple[Literal["s"]]
reveal_type(type(Sub("s")) is Sub)  # expect: Literal[True]
reveal_type(Sub("s", 4).size)  # expect: Literal[4]

# --- One object kept on the class and given each time.


class Cached(object):
    made = None

    def __new__(cls):
        if cls.made is None:
            cls.made = object.__new__(cls)
        return cls.made

    def __init__(self):
        self.ready = True


first = Cached()
reveal_type(first is Cached())  # expect: Literal[True]
reveal_type(first.ready)  # expect: Literal[True]

# --- `object.__new__` called outside: an object of the class, with no `__init__` run.


def bare():
    return object.__new__(Captured)


reveal_type(hasattr(bare(), "name"))  # expect: Literal[False]
