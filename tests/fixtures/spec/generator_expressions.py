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
reveal_type(sorted(lengths))  # expect: list[int]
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

# --- In a function, held in a name it reads once: it runs where that read is.
def held(models):
    keys = (tag(model) for model in models)
    lengths = (len(model) for model in models)
    pairs = ((model, 1) for model in models)
    return (head(*keys), sorted(lengths), dict(pairs)["Article"])


reveal_type(held(["Article"]))  # expect: tuple[tuple[Literal["app"], Literal["Article"]], list[Literal[7]], Literal[1]]


def runs_when_gone_through():
    seen = []
    gen = (seen.append(n) for n in [1])
    before = list(seen)
    list(gen)
    return (before, seen)


reveal_type(runs_when_gone_through())  # expect: tuple[list[Never], list[Literal[1]]]


def reads_as_it_runs():
    growing = ["first"]
    later = (item.upper() for item in growing)
    growing.append("second")
    upper = list(later)
    return (upper, len(upper))


reveal_type(reads_as_it_runs())  # expect: tuple[list[Literal["FIRST"] | Literal["SECOND"]], Literal[2]]


def never_gone_through(flag):
    seen = []
    gen = (seen.append(n) for n in [1])
    if flag:
        return list(gen)
    return seen


reveal_type(never_gone_through(False))  # expect: list[Never]


# Gone through twice, the second time it gives nothing; in a loop, once each time round.
def twice():
    gen = (n for n in [1])
    first = list(gen)
    second = list(gen)
    return (first, second)


reveal_type(twice()[1])  # expect: list[Never]


def in_a_loop():
    gen = (n for n in [1])
    out = []
    for _ in range(2):
        out.append(list(gen))
    return out


reveal_type(in_a_loop()[1])  # expect: list[Never]

# --- Its first iterable is evaluated where it is written, and the rest only as it runs.
calls = []


def source():
    calls.append("source")
    return [1, 2]


made = (n * 2 for n in source())
reveal_type(calls)  # expect: list[Literal["source"]]
reveal_type(list(made))  # expect: list[int]
