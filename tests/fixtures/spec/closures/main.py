# Closures, as the language reference defines them (4.2.2, resolution of names): a name a
# function uses but does not bind is resolved in the nearest function around its definition
# that binds it. It is that run's variable, whoever calls the function, and while that run is
# still going, or after it has returned: the function reads what the variable holds when it
# reads it, and a `nonlocal` assignment (7.13) changes it for the run and for every other
# function defined in it.
#
# Each `# expect:` is what Python determines at that point; the conformance test
# (tests/spec.rs) compares the checker's answer with it, and has Python confirm it.
from callbacks import call_back, call_twice


def call_here(fn, *args):
    return fn(*args)


# --- Called back while the run it was defined in is still going.
def reads_free(field):
    def resolve(model, related):
        return (model, related, field)

    return (call_here(resolve, "m", "r"), call_back(resolve, "m", "r"))


reveal_type(reads_free("f"))  # expect: tuple[tuple[Literal["m"], Literal["r"], Literal["f"]], tuple[Literal["m"], Literal["r"], Literal["f"]]]


# As django's ForeignKey does: a closure handed on with a keyword.
def with_keyword(field):
    def resolve(model, related, field):
        return (model, related, field)

    return call_back(resolve, "m", "r", field=field)


reveal_type(with_keyword("f"))  # expect: tuple[Literal["m"], Literal["r"], Literal["f"]]


# What the variable holds when the closure reads it: bound again after it was defined.
def late_binding():
    value = "early"

    def read():
        return value

    value = "late"
    return call_back(read)


reveal_type(late_binding())  # expect: Literal["late"]


# A `nonlocal` assignment changes the run's own variable, seen once the call is back.
def counted():
    count = 0

    def bump():
        nonlocal count
        count += 1
        return count

    last = call_twice(bump)
    return (last, count)


reveal_type(counted())  # expect: tuple[Literal[2], Literal[2]]


# Two closures of one run share its variables.
def shared():
    seen = []

    def add(item):
        seen.append(item)

    def total():
        return len(seen)

    call_back(add, "a")
    call_here(add, "b")
    return (seen, call_back(total))


reveal_type(shared())  # expect: tuple[list[Literal["a"] | Literal["b"]], Literal[2]]


# --- Nested: the function around the closure's own definition is itself a closure.
def outer(prefix):
    def middle(name):
        def inner():
            return prefix + name

        return call_back(inner)

    return call_back(middle, "x")


reveal_type(outer("p-"))  # expect: Literal["p-x"]


# --- Called after the run it was defined in has returned.
def make():
    kept = "kept"

    def read():
        return kept

    return read


reveal_type(call_back(make()))  # expect: Literal["kept"]
