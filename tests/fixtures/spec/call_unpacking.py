# Calls that unpack with `*`, as the language reference defines them (6.3.4): `*iterable` passes
# the iterable's items as positional arguments, in order, after those before it. Each fills the
# next positional parameter, and those left over go to `*args`, a tuple. A tuple, list or
# `range` of known items passes those items; a list, set, dict (its keys), string or generator
# whose items are not known one by one passes items of a number not known, each of its element
# type; a parameter then may be given one, and `*args` is a tuple of them, its length not known.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


def pair(a, b):
    return (a, b)


def gather(*items):
    return items


def head(first, *others):
    return first


def head_or(first="none", *others):
    return first


# --- Items known one by one, held in a name or written out.
as_tuple = ("x", "y")
as_list = ["x", "y"]
reveal_type(pair(*as_tuple))  # expect: tuple[Literal["x"], Literal["y"]]
reveal_type(pair(*as_list))  # expect: tuple[Literal["x"], Literal["y"]]
reveal_type(pair(*["x", "y"]))  # expect: tuple[Literal["x"], Literal["y"]]
reveal_type(gather(*as_list))  # expect: tuple[Literal["x"], Literal["y"]]
reveal_type(gather(1, *as_tuple))  # expect: tuple[Literal[1], Literal["x"], Literal["y"]]
reveal_type(pair(*range(2)))  # expect: tuple[Literal[0], Literal[1]]


# --- Items of a number not known: a dict's keys, a string, a generator.
reveal_type(head(*{"k": 1}))  # expect: Literal["k"]
reveal_type(head(*"ab"))  # expect: str
reveal_type(head_or(*{"k": 1}))  # expect: Literal["k"]
reveal_type(len(gather(*"ab")))  # expect: int


def tag(name):
    return ("app", name)


names = ["Article", "Reporter"]
keys = (tag(name) for name in names)
reveal_type(head(*keys))  # expect: tuple[Literal["app"], Literal["Article"]]


# As django's app registry is asked: a method given a function and the keys of the models it
# waits for, unpacked from a generator.
class Registry:
    def __init__(self):
        self.waiting = []

    def lazy_model_operation(self, function, *model_keys):
        self.waiting.append(function)
        return len(model_keys)


registry = Registry()
reveal_type(registry.lazy_model_operation(tag, *(tag(name) for name in names)))  # expect: Literal[2]
reveal_type(registry.waiting[0] is tag)  # expect: Literal[True]


# What a function was given in `*args`, handed on with `*args`.
def forward(*args):
    return gather(*args)


reveal_type(forward("a", "b"))  # expect: tuple[Literal["a"], Literal["b"]]
reveal_type(head(*forward(*"ab")))  # expect: str


# `*args` given items of a number not known is a tuple: an item, a slice, its length.
def parts(*args):
    return (args[0], args[-1], args[1:], len(args), tuple(args), isinstance(args, tuple))


reveal_type(parts(*"ab"))  # expect: tuple[str, str, tuple[str, ...], int, tuple[str, ...], Literal[True]]
reveal_type(parts(*{"k": 1})[0])  # expect: Literal["k"]
