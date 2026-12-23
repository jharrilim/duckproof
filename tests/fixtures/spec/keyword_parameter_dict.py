# Function definitions (8.7): a parameter written `**name` is initialized to a new ordered
# mapping receiving any excess keyword arguments. It is a dict of its own, whatever the caller
# unpacked into the call, with strings for keys: changing it changes nothing the caller holds, and
# changing its size while a loop goes through it makes the loop's next step raise `RuntimeError`
# (Library Reference, "Mapping Types").
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.


def kind(**options):
    reveal_type(isinstance(options, dict))  # expect: Literal[True]
    return sorted(options)


def add_default(**options):
    options["verbose"] = 1
    return options


def strip_private(**options):
    try:
        for key in options:
            if key.startswith("_"):
                del options[key]
    except RuntimeError:
        return "changed while looping"
    return options


def strip_copy(**options):
    for key in list(options):
        if key.startswith("_"):
            del options[key]
    return options


given = {"a": 1}
reveal_type(kind(a=1, b=2))  # expect: list[str]
returned = add_default(**given)
reveal_type("verbose" in given)  # expect: Literal[False]
reveal_type("verbose" in returned)  # expect: Literal[True]
reveal_type(strip_private(_x=1, y=2))  # expect: Literal["changed while looping"]
reveal_type(strip_copy(_x=1, y=2))  # expect: dict[str, int]


# A parameter written `*name` is initialized to a tuple receiving any excess positional
# parameters, defaulting to the empty tuple.
def positional(*args):
    return isinstance(args, tuple), len(args)


reveal_type(positional())  # expect: tuple[Literal[True], Literal[0]]
reveal_type(positional(1, 2)[1])  # expect: Literal[2]
