# Generator expressions, as the language reference defines them (6.2.8): a generator expression
# makes a generator, as a generator function's call does, whose body is the expression's `for`
# and `if` clauses yielding its element. Only the iterable of the first `for` is evaluated where
# the expression is written (and an iterator asked of it); the rest runs as the generator is gone
# through, reading what names and objects hold then, if it is gone through at all.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


def head(first, *others):
    return first


def tag(name):
    return ("app", name)


# --- Gone through where it is written: what it gives, item by item.
names = ["Article", "Reporter"]
reveal_type(tuple(tag(name) for name in names))  # expect: tuple[tuple[Literal["app"], Literal["Article"]], tuple[Literal["app"], Literal["Reporter"]]]
reveal_type(head(*(tag(name) for name in names)))  # expect: tuple[Literal["app"], Literal["Article"]]

# --- Held, and gone through later: what its element gives then.
keys = (tag(name) for name in names)
reveal_type(head(*keys))  # expect: tuple[Literal["app"], Literal["Article"]]
lengths = (len(name) for name in names)
reveal_type(sum(lengths))  # expect: int
pairs = ((name, 1) for name in names)
reveal_type(dict(pairs)["Article"])  # expect: Literal[1]


# Made in a function and handed on, as django's lazy_related_operation does.
def keys_of(models):
    model_keys = (tag(model) for model in models)
    return head(*model_keys)


reveal_type(keys_of(["Article"]))  # expect: tuple[Literal["app"], Literal["Article"]]

# --- What it reads is read as it runs: added after it was made, or bound to another value.
growing = ["first"]
later = (item.upper() for item in growing)
growing.append("second")
reveal_type(list(later))  # expect: list[str]
suffix = "-a"
named = (name + suffix for name in ["x"])
suffix = 1.5
reveal_type(type(head(*(str(n) for n in [suffix]))))  # expect: type[str]

# --- Its first iterable is evaluated where it is written, and the rest only as it runs.
calls = []


def source():
    calls.append("source")
    return [1, 2]


made = (n * 2 for n in source())
reveal_type(calls)  # expect: list[Literal["source"]]
reveal_type(list(made))  # expect: list[int]
